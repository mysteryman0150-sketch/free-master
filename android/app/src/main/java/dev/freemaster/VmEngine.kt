package dev.freemaster

import top.niunaijun.blackbox.BlackBoxCore

/** Thin wrapper around the BlackBox engine. Each Free Master VM maps to one virtual user. */
object VmEngine {
    /** First engine start-up error, if any (shown to the user instead of a silent failure). */
    @Volatile
    var initError: String? = null

    private fun userIdFor(vmId: Int) = (vmId - 1).coerceAtLeast(0)

    /**
     * Copies [pkg] into the virtual space of VM [vmId] (first time only) and starts it there.
     * Blocking: call it off the main thread.
     */
    fun launch(pkg: String, vmId: Int): Result<Unit> = runCatching {
        initError?.let { error("engine did not start ($it)") }
        val core = BlackBoxCore.get()
        val uid = userIdFor(vmId)

        if (core.users.none { it.id == uid }) core.createUser(uid)

        if (!core.isInstalled(pkg, uid)) {
            val result = core.installPackageAsUser(pkg, uid)
            if (!result.success) error("install failed: ${result.msg ?: "unknown reason"}")
        }
        if (!core.launchApk(pkg, uid)) error("the engine could not start the app")
    }

    /** Removes the app's virtual copy (its data inside the VM is deleted). */
    fun remove(pkg: String, vmId: Int) {
        runCatching { BlackBoxCore.get().uninstallPackageAsUser(pkg, userIdFor(vmId)) }
    }
}
