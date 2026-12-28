package rocks.spotifast.atv

import android.app.Application
import android.util.Log

class SpotifastApplication : Application() {
    var nativeInitStatus: Int = -999
        private set

    lateinit var keystoreSealer: AndroidKeystoreSealer
        private set

    override fun onCreate() {
        super.onCreate()
        keystoreSealer = AndroidKeystoreSealer()
        nativeInitStatus = NativeBridge.nativeInitAndroid(this, keystoreSealer)
        Log.i("SpotifastATV", "nativeInitAndroid returned $nativeInitStatus")
    }
}
