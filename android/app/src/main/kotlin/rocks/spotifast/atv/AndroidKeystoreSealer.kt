package rocks.spotifast.atv

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Log
import java.security.KeyStore
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Hardware TEE-backed AES-256-GCM sealer for Spotifast credential files.
 *
 * - Uses `setUserAuthenticationRequired(false)` so silent credential restore
 *   works across Nvidia Shield TV Pro reboots.
 * - Binds Spotifast's `context` bytes as GCM Associated Authenticated Data (AAD).
 * - Returns `null` on invalidated/tampered keys so Rust cleanly prompts re-sign-in.
 */
class AndroidKeystoreSealer {
    companion object {
        private const val TAG = "SpotifastKeystore"
        private const val PROVIDER = "AndroidKeyStore"
        private const val KEY_ALIAS = "spotifast_atv_credentials_v1"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val IV_LENGTH_BYTES = 12
        private const val TAG_LENGTH_BITS = 128
    }

    private fun getOrCreateKey(): SecretKey {
        val ks = KeyStore.getInstance(PROVIDER).apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }

        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(false)
            .build()
        keyGen.init(spec)
        return keyGen.generateKey()
    }

    fun seal(secret: ByteArray, context: ByteArray): ByteArray? = try {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
        if (context.isNotEmpty()) {
            cipher.updateAAD(context)
        }
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(secret)
        ByteArray(iv.size + ciphertext.size).apply {
            System.arraycopy(iv, 0, this, 0, iv.size)
            System.arraycopy(ciphertext, 0, this, iv.size, ciphertext.size)
        }
    } catch (t: Throwable) {
        Log.e(TAG, "Keystore seal failed: ${t.javaClass.simpleName}")
        null
    }

    fun open(sealed: ByteArray, context: ByteArray): ByteArray? {
        if (sealed.size <= IV_LENGTH_BYTES) return null
        return try {
            val iv = sealed.copyOfRange(0, IV_LENGTH_BYTES)
            val ciphertext = sealed.copyOfRange(IV_LENGTH_BYTES, sealed.size)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(TAG_LENGTH_BITS, iv))
            if (context.isNotEmpty()) {
                cipher.updateAAD(context)
            }
            cipher.doFinal(ciphertext)
        } catch (_: AEADBadTagException) {
            Log.w(TAG, "Credential AAD/tag check failed; prompting re-sign-in")
            null
        } catch (_: KeyPermanentlyInvalidatedException) {
            Log.w(TAG, "Keystore key invalidated; prompting re-sign-in")
            null
        } catch (t: Throwable) {
            Log.e(TAG, "Keystore open failed: ${t.javaClass.simpleName}")
            null
        }
    }
}
