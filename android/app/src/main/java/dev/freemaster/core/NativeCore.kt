package dev.freemaster.core

import com.sun.jna.Library
import com.sun.jna.Native
import com.sun.jna.Pointer
import com.sun.jna.ptr.IntByReference
import org.json.JSONObject

/** Raw C ABI of libfree_master_core.so (see core/src/ffi.rs). u32 maps to Int, u64 to Long. */
interface FmLib : Library {
    fun fm_manager_new(maxVms: Int, ramBudgetMb: Int): Pointer?
    fun fm_manager_free(h: Pointer?)
    fun fm_recommended_budget_mb(totalRamMb: Int): Int
    fun fm_create_vm_ex(h: Pointer?, name: String, settings: String, outId: IntByReference?): Int
    fun fm_update_vm(h: Pointer?, id: Int, settings: String): Int
    fun fm_start(h: Pointer?, id: Int): Int
    fun fm_stop(h: Pointer?, id: Int): Int
    fun fm_pause(h: Pointer?, id: Int): Int
    fun fm_resume(h: Pointer?, id: Int): Int
    fun fm_delete_vm(h: Pointer?, id: Int): Int
    fun fm_touch(h: Pointer?, id: Int, nowSecs: Long): Int
    fun fm_tick(h: Pointer?, nowSecs: Long): Int
    fun fm_set_host(h: Pointer?, totalRamMb: Int, cpuCores: Int, batteryPct: Int, charging: Int, thermal: Int): Int
    fun fm_recommend(
        totalRamMb: Int, cpuCores: Int, batteryPct: Int, charging: Int, thermal: Int, preset: Int, android: Int,
    ): Pointer?
    fun fm_clone_app(h: Pointer?, vmId: Int, pkg: String, label: String, flags: Int): Int
    fun fm_remove_app(h: Pointer?, vmId: Int, pkg: String): Int
    fun fm_set_app_isolation(h: Pointer?, vmId: Int, pkg: String, flags: Int): Int
    fun fm_state_json(h: Pointer?): Pointer?
    fun fm_save(h: Pointer?): Pointer?
    fun fm_load(text: String, maxVms: Int, ramBudgetMb: Int): Pointer?
    fun fm_last_error(h: Pointer?): Pointer?
    fun fm_string_free(s: Pointer?)
}

class FmException(val code: Int, message: String) : Exception(message)

/** What the phone reports right now. thermal: 0 normal, 1 warm, 2 hot. */
data class HostSnapshot(
    val totalRamMb: Int,
    val cpuCores: Int,
    val batteryPct: Int,
    val charging: Boolean,
    val thermal: Int,
)

/** Thin, safe wrapper. One instance owns one native manager. */
class NativeCore private constructor(private val lib: FmLib, private var handle: Pointer?) : AutoCloseable {

    companion object {
        const val PRESET_BALANCED = 0
        const val PRESET_PERFORMANCE = 1
        const val PRESET_BATTERY_SAVER = 2

        // Force UTF-8 for String arguments, otherwise Polish letters in VM names can get mangled.
        private val lib: FmLib by lazy {
            System.setProperty("jna.encoding", "UTF-8")
            Native.load("free_master_core", FmLib::class.java)
        }

        fun create(maxVms: Int, ramBudgetMb: Int): NativeCore =
            NativeCore(lib, lib.fm_manager_new(maxVms, ramBudgetMb) ?: error("native init failed"))

        /** Returns null if [saved] is corrupt (or from an older format), so the caller can start fresh. */
        fun restore(saved: String, maxVms: Int, ramBudgetMb: Int): NativeCore? =
            lib.fm_load(saved, maxVms, ramBudgetMb)?.let { NativeCore(lib, it) }

        fun recommendedBudgetMb(totalRamMb: Int): Int = lib.fm_recommended_budget_mb(totalRamMb)

        /** `key=value;key=value` text understood by the core. */
        fun toKv(settings: Map<String, String>): String =
            settings.entries.joinToString(";") { "${it.key}=${it.value}" }

        fun fromKv(kv: String): Map<String, String> =
            kv.split(';').filter { it.contains('=') }.associate { it.substringBefore('=') to it.substringAfter('=') }
    }

    private fun takeString(p: Pointer?): String? {
        if (p == null) return null
        return try { p.getString(0, "UTF-8") } finally { lib.fm_string_free(p) }
    }

    private fun check(code: Int) {
        if (code != 0) throw FmException(code, takeString(lib.fm_last_error(handle)) ?: "error $code")
    }

    fun createVm(name: String, settings: Map<String, String>): Int {
        val out = IntByReference()
        check(lib.fm_create_vm_ex(handle, name, toKv(settings), out))
        return out.value
    }

    fun updateVm(id: Int, settings: Map<String, String>) = check(lib.fm_update_vm(handle, id, toKv(settings)))

    /** Settings tuned for this phone. [preset] is one of the PRESET_* constants. */
    fun recommend(host: HostSnapshot, preset: Int, android: Int): Map<String, String> {
        val kv = takeString(
            lib.fm_recommend(
                host.totalRamMb, host.cpuCores, host.batteryPct,
                if (host.charging) 1 else 0, host.thermal, preset, android,
            ),
        ) ?: throw FmException(-3, "recommendation failed")
        return fromKv(kv)
    }

    fun setHost(host: HostSnapshot) = check(
        lib.fm_set_host(handle, host.totalRamMb, host.cpuCores, host.batteryPct, if (host.charging) 1 else 0, host.thermal),
    )

    fun start(id: Int) = check(lib.fm_start(handle, id))
    fun stop(id: Int) = check(lib.fm_stop(handle, id))
    fun pause(id: Int) = check(lib.fm_pause(handle, id))
    fun resume(id: Int) = check(lib.fm_resume(handle, id))
    fun delete(id: Int) = check(lib.fm_delete_vm(handle, id))
    fun touch(id: Int, nowSecs: Long) = check(lib.fm_touch(handle, id, nowSecs))

    /** Pauses idle VMs; returns how many were paused. */
    fun tick(nowSecs: Long): Int = lib.fm_tick(handle, nowSecs)

    fun cloneApp(vmId: Int, pkg: String, label: String, flags: Int = 7) =
        check(lib.fm_clone_app(handle, vmId, pkg, label, flags))
    fun removeApp(vmId: Int, pkg: String) = check(lib.fm_remove_app(handle, vmId, pkg))

    /** Privacy flags: 1 hide contacts, 2 hide SMS, 4 hide device id, 8 block network. */
    fun setAppIsolation(vmId: Int, pkg: String, flags: Int) =
        check(lib.fm_set_app_isolation(handle, vmId, pkg, flags))

    fun state(): JSONObject = JSONObject(takeString(lib.fm_state_json(handle)) ?: "{}")
    fun save(): String? = takeString(lib.fm_save(handle))

    override fun close() {
        lib.fm_manager_free(handle)
        handle = null
    }
}
