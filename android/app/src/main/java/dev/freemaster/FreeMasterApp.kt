package dev.freemaster

import android.app.Application
import android.content.Context
import android.util.Log
import top.niunaijun.blackbox.BlackBoxCore
import top.niunaijun.blackbox.app.configuration.ClientConfiguration

/**
 * The engine hooks into the process at start-up. This class runs in the main process and in every
 * virtual process the engine creates, so keep it light.
 */
class FreeMasterApp : Application() {

    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        engineStep("closeCodeInit") { BlackBoxCore.get().closeCodeInit() }
        engineStep("beforeMainApplicationAttach") { BlackBoxCore.get().onBeforeMainApplicationAttach(this, base) }
        engineStep("doAttachBaseContext") {
            BlackBoxCore.get().doAttachBaseContext(
                base,
                object : ClientConfiguration() {
                    override fun getHostPackageName(): String = base.packageName
                },
            )
        }
        engineStep("afterMainApplicationAttach") { BlackBoxCore.get().onAfterMainApplicationAttach(this, base) }
    }

    override fun onCreate() {
        super.onCreate()
        engineStep("doCreate") { BlackBoxCore.get().doCreate() }
    }

    private fun engineStep(name: String, block: () -> Unit) {
        try {
            block()
        } catch (t: Throwable) {
            Log.e("FreeMaster", "Engine step '$name' failed", t)
            if (VmEngine.initError == null) VmEngine.initError = "$name: ${t.message ?: t.javaClass.simpleName}"
        }
    }
}
