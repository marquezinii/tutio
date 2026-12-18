package app.tutio.android

import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // Dark app: light status/navigation bar icons over the artwork, drawn edge to edge.
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
    )
    super.onCreate(savedInstanceState)
    UpdateNotice.opened(applicationContext, intent)
  }

  // Opened from the update notification. Here rather than in UpdatePlugin: when Android killed
  // the process but kept the task, it recreates this activity with its first intent and hands
  // the notification's over through onNewIntent, before Tauri has loaded any plugin.
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    UpdateNotice.opened(applicationContext, intent)
  }
}
