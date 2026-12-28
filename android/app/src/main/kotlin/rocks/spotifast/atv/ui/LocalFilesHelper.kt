package rocks.spotifast.atv.ui

import android.content.Context
import android.os.Build
import android.os.storage.StorageManager

data class LocalVolume(
    val label: String,
    val path: String,
)

/**
 * Enumerates mounted Shield TV Pro internal and USB storage volumes without
 * relying on `ACTION_OPEN_DOCUMENT_TREE` (which is missing on many TV builds).
 */
fun listStorageVolumes(context: Context): List<LocalVolume> {
    val result = mutableListOf<LocalVolume>()
    val sm = context.getSystemService(StorageManager::class.java)
    if (sm != null) {
        sm.storageVolumes.forEach { vol ->
            val dir = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                vol.directory
            } else {
                null
            }
            val label = vol.getDescription(context) ?: "Storage"
            val path = dir?.absolutePath ?: return@forEach
            result.add(LocalVolume(label = label, path = path))
        }
    }
    context.getExternalFilesDirs(null).filterNotNull().forEachIndexed { idx, dir ->
        val path = dir.absolutePath
        if (result.none { it.path == path }) {
            result.add(LocalVolume(label = "App Files #$idx", path = path))
        }
    }
    return result
}
