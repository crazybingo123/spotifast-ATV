package rocks.spotifast.atv

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.util.Log
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Foreground `mediaPlayback` service keeping Spotifast TV playback and
 * Spotify Connect discovery alive when the user presses Home.
 *
 * - Acquires a `WifiManager.MulticastLock` so mDNS discovery (Cast/Sonos) works.
 * - Exposes a `MediaSession` synced to actor playback state & metadata so
 *   TV/CEC media keys control playback globally.
 * - Requests audio focus and pauses cleanly on transient/permanent loss.
 */
class PlaybackService : Service() {

    companion object {
        private const val TAG = "SpotifastPlaybackSvc"
        private const val CHANNEL_ID = "spotifast_playback"
        private const val NOTIFICATION_ID = 1001

        fun start(context: Context) {
            val intent = Intent(context, PlaybackService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }
    }

    private var multicastLock: WifiManager.MulticastLock? = null
    private var audioManager: AudioManager? = null
    private var focusRequest: AudioFocusRequest? = null
    private var mediaSession: MediaSession? = null
    private var pausedByFocusLoss = false
    private val syncRunning = AtomicBoolean(false)
    private var syncThread: Thread? = null

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                Log.i(TAG, "Audio focus lost permanently; pausing playback")
                pausedByFocusLoss = false
                NativeBridge.nativeDispatchCommand("pause", "")
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                Log.i(TAG, "Audio focus lost transiently; pausing playback")
                pausedByFocusLoss = true
                NativeBridge.nativeDispatchCommand("pause", "")
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                Log.d(TAG, "Audio focus duck requested")
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                Log.i(TAG, "Audio focus gained")
                if (pausedByFocusLoss) {
                    pausedByFocusLoss = false
                    NativeBridge.nativeDispatchCommand("play", "")
                }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        createChannel()
        initMediaSession()
        acquireMulticastLock()
        requestAudioFocus()
        startForegroundCompat()
        startMediaSessionSync()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_STICKY

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        syncRunning.set(false)
        syncThread?.interrupt()
        syncThread = null
        releaseAudioFocus()
        releaseMulticastLock()
        mediaSession?.isActive = false
        mediaSession?.release()
        mediaSession = null
        super.onDestroy()
    }

    private fun startMediaSessionSync() {
        syncRunning.set(true)
        syncThread = Thread({
            var lastTrackId: String? = null
            var lastPlaying: Boolean? = null
            val actions = PlaybackState.ACTION_PLAY or
                PlaybackState.ACTION_PAUSE or
                PlaybackState.ACTION_PLAY_PAUSE or
                PlaybackState.ACTION_SKIP_TO_NEXT or
                PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                PlaybackState.ACTION_SEEK_TO

            while (syncRunning.get()) {
                try {
                    val session = mediaSession
                    if (session != null) {
                        val snap = JSONObject(NativeBridge.nativeGetSnapshotJson())
                        val playing = snap.optBoolean("is_playing", false)
                        val posMs = snap.optLong("anchor_position_ms", 0L)
                        val trackObj = snap.optJSONObject("current_track")
                        val trackId = trackObj?.optString("id")

                        if (trackObj != null && trackId != lastTrackId) {
                            lastTrackId = trackId
                            session.setMetadata(
                                MediaMetadata.Builder()
                                    .putString(MediaMetadata.METADATA_KEY_TITLE, trackObj.optString("title"))
                                    .putString(MediaMetadata.METADATA_KEY_ARTIST, trackObj.optString("artist"))
                                    .putString(MediaMetadata.METADATA_KEY_ALBUM, trackObj.optString("album"))
                                    .putLong(MediaMetadata.METADATA_KEY_DURATION, trackObj.optLong("duration_ms", 0L))
                                    .build(),
                            )
                        }

                        if (playing != lastPlaying || playing) {
                            lastPlaying = playing
                            val state = if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
                            session.setPlaybackState(
                                PlaybackState.Builder()
                                    .setActions(actions)
                                    .setState(state, posMs, if (playing) 1.0f else 0.0f)
                                    .build(),
                            )
                        }
                    }
                    Thread.sleep(1000)
                } catch (_: InterruptedException) {
                    break
                } catch (_: Throwable) {
                    try {
                        Thread.sleep(2000)
                    } catch (_: InterruptedException) {
                        break
                    }
                }
            }
        }, "spotifast-mediasession-sync").apply {
            isDaemon = true
            start()
        }
    }

    private fun initMediaSession() {
        val session = MediaSession(this, "SpotifastTV").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() {
                    NativeBridge.nativeDispatchCommand("play", "")
                }

                override fun onPause() {
                    NativeBridge.nativeDispatchCommand("pause", "")
                }

                override fun onSkipToNext() {
                    NativeBridge.nativeDispatchCommand("next", "")
                }

                override fun onSkipToPrevious() {
                    NativeBridge.nativeDispatchCommand("previous", "")
                }

                override fun onSeekTo(pos: Long) {
                    NativeBridge.nativeDispatchCommand("seek_ms", pos.coerceAtLeast(0L).toString())
                }
            })
            setPlaybackState(
                PlaybackState.Builder()
                    .setActions(
                        PlaybackState.ACTION_PLAY or
                            PlaybackState.ACTION_PAUSE or
                            PlaybackState.ACTION_PLAY_PAUSE or
                            PlaybackState.ACTION_SKIP_TO_NEXT or
                            PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                            PlaybackState.ACTION_SEEK_TO,
                    )
                    .setState(PlaybackState.STATE_PAUSED, 0L, 1.0f)
                    .build(),
            )
            isActive = true
        }
        mediaSession = session
    }

    private fun startForegroundCompat() {
        val notification = Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("Spotifast TV")
            .setContentText("Ready for playback & Spotify Connect")
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setOngoing(true)
            .setStyle(Notification.MediaStyle().setMediaSession(mediaSession?.sessionToken))
            .build()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK,
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun createChannel() {
        val mgr = getSystemService(NotificationManager::class.java) ?: return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Spotifast Playback",
            NotificationManager.IMPORTANCE_LOW,
        )
        mgr.createNotificationChannel(channel)
    }

    private fun acquireMulticastLock() {
        try {
            val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
            multicastLock = wifi.createMulticastLock("spotifast-mdns").apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Could not acquire MulticastLock: ${t.message}")
        }
    }

    private fun releaseMulticastLock() {
        try {
            multicastLock?.takeIf { it.isHeld }?.release()
        } catch (_: Throwable) {
        }
        multicastLock = null
    }

    private fun requestAudioFocus() {
        val mgr = getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return
        audioManager = mgr
        val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setOnAudioFocusChangeListener(focusListener)
            .build()
        focusRequest = req
        mgr.requestAudioFocus(req)
    }

    private fun releaseAudioFocus() {
        focusRequest?.let { req ->
            audioManager?.abandonAudioFocusRequest(req)
        }
        focusRequest = null
    }
}
