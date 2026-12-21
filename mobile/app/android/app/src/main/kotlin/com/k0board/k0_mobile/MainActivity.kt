package com.k0board.k0_mobile

import android.media.AudioAttributes
import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import io.flutter.embedding.android.FlutterFragmentActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.util.Locale

// A fragment activity: what asks for the finger or the face is a fragment.
class MainActivity : FlutterFragmentActivity() {
    private var voice: DriveVoice? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "k0/voice").setMethodCallHandler { call, result ->
            when (call.method) {
                "speak" -> (voice ?: DriveVoice(this).also { voice = it }).speak(call.argument("text") ?: "", call.argument("lang") ?: "en", result)
                "stop" -> { voice?.stop(); result.success(null) }
                else -> result.notImplemented()
            }
        }
    }

    override fun onDestroy() {
        voice?.close()
        voice = null
        super.onDestroy()
    }
}

/** The device's own voice, for the driving mode: `speak` answers when it has finished, or was stopped. */
private class DriveVoice(private val activity: MainActivity) {
    private var ready: Boolean? = null
    private var waiting: (() -> Unit)? = null
    private var said: MethodChannel.Result? = null
    private var n = 0
    private val tts: TextToSpeech = TextToSpeech(activity) { status ->
        activity.runOnUiThread {
            ready = status == TextToSpeech.SUCCESS
            waiting?.invoke()
            waiting = null
        }
    }

    init {
        tts.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(id: String?) {}
            override fun onDone(id: String?) = over(id, null)
            override fun onStop(id: String?, interrupted: Boolean) = over(id, null)
            @Deprecated("Deprecated in Java") override fun onError(id: String?) = over(id, "the voice failed")
            override fun onError(id: String?, code: Int) = over(id, "the voice failed: $code")
        })
        // Beside the microphone of a conversation: the device takes it out of what it hears.
        tts.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANT).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
    }

    private fun over(id: String?, why: String?) = activity.runOnUiThread { if (id == "$n") answer(why) }

    private fun answer(why: String?) {
        val r = said ?: return
        said = null
        if (why == null) r.success(null) else r.error("voice", why, null)
    }

    fun speak(text: String, lang: String, result: MethodChannel.Result) {
        answer(null)
        said = result
        val go = {
            val place = if (lang == "it") Locale.ITALY else Locale.US
            when {
                ready != true -> answer("this device has no voice")
                tts.setLanguage(place) < TextToSpeech.LANG_AVAILABLE -> answer("this device has no voice for $lang")
                tts.speak(text, TextToSpeech.QUEUE_FLUSH, null, "${++n}") != TextToSpeech.SUCCESS -> answer("the voice did not start")
            }
        }
        if (ready == null) waiting = go else go()
    }

    fun stop() {
        waiting = null
        tts.stop()
        answer(null)
    }

    fun close() = tts.shutdown()
}
