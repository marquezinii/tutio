package app.tutio.android

import androidx.media3.exoplayer.Renderer
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.lang.reflect.Proxy

/** The shifted text renderer around a stand-in for Media3's, on the plain JVM. */
class SubtitleShiftTest {
  private fun shifted(ended: Boolean, final: Boolean, readToEnd: Boolean): Renderer {
    val inner = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(Renderer::class.java)) { _, method, _ ->
      when (method.name) {
        "isEnded" -> ended
        "isCurrentStreamFinal" -> final
        "hasReadStreamToEnd" -> readToEnd
        else -> throw UnsupportedOperationException(method.name)
      }
    }
    return SubtitleShift().Shifted(inner as Renderer)
  }

  @Test
  fun a_last_line_past_the_end_doesnt_keep_the_film_from_ending() {
    // Every line was read and no other stream follows: the picture and the sound decide the end.
    assertTrue(shifted(ended = false, final = true, readToEnd = true).isEnded)
    // Lines still to read, or another stream after this one.
    assertFalse(shifted(ended = false, final = true, readToEnd = false).isEnded)
    assertFalse(shifted(ended = false, final = false, readToEnd = true).isEnded)
    assertTrue(shifted(ended = true, final = false, readToEnd = false).isEnded)
  }
}
