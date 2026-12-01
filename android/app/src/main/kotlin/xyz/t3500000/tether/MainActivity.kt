package xyz.t3500000.tether

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import xyz.t3500000.tether.ui.App
import xyz.t3500000.tether.ui.TetherTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val tether = (application as TetherApp).tether
        setContent { TetherTheme { App(tether) } }
    }
}
