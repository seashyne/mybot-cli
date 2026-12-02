package ai.mybot.android

import ai.mybot.android.di.AppContainer
import android.app.Application
import java.security.Security
import org.bouncycastle.jce.provider.BouncyCastleProvider

class MybotApp : Application() {
    lateinit var container: AppContainer
        private set

    override fun onCreate() {
        super.onCreate()
        // sshj needs a provider that can do ed25519 and the modern key exchange.
        Security.insertProviderAt(BouncyCastleProvider(), 1)
        container = AppContainer(this)
    }
}
