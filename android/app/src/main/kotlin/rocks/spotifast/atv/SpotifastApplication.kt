package rocks.spotifast.atv

import android.app.Application
import android.util.Log

class SpotifastApplication : Application() {
    var nativeInitStatus: Int = -999
        private set

    override fun onCreate() {
        super.onCreate()
        nativeInitStatus = NativeBridge.nativeInitAndroid(this)
        Log.i("SpotifastATV", "nativeInitAndroid returned $nativeInitStatus")
    }
}
