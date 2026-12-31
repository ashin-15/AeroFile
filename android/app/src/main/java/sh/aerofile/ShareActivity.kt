package sh.aerofile

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.os.Bundle

/**
 * Hands a share to the one MainActivity. winit allows one event loop per process, so a second
 * MainActivity closes at once, loses the share and leaves dialogs and file results tied to it.
 */
class ShareActivity : Activity() {
    companion object {
        const val SHARED = "sh.aerofile.SHARED"
    }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        // The launcher's own intent, so its icon later resumes this task instead of adding a second
        // MainActivity to it. CLEAR_TOP reaches MainActivity even under an open file picker.
        val main = Intent.makeMainActivity(ComponentName(this, MainActivity::class.java))
            .addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
            .putExtra(SHARED, intent)
        // Read access to the shared files passes on only through clip data, never through extras.
        main.clipData = intent.clipData
        startActivity(main)
        finish()
    }
}
