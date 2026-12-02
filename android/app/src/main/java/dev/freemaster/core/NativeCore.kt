package dev.freemaster.core

import com.sun.jna.Library
import com.sun.jna.Native
import com.sun.jna.Pointer
import com.sun.jna.ptr.IntByReference
import org.json.JSONObject

/** Raw C ABI of libfree_master_core.so (see core/src/ffi.rs). u32 maps to Int. */
interface FmLib : Library {
    fun fm_manager_new(maxVms: Int, ramBudgetMb: Int): Pointer?
    fun fm_manager_free(h: Pointer?)
    fun fm_create_vm(
        h: Pointer?, name: String, android: Int, ramMb: Int, storageMb: Int,
        maxFps: Int, renderer: Int, background: Int, outId: IntByReference?,
    ): Int
    fun fm_start(h: Pointer?, id: Int): Int
    fun fm_stop(h: Pointer?, id: Int): Int
    fun fm_pause(h: Pointer?, id: Int): Int
    fun fm_resume(h: Pointer?, id: Int): Int
    fun fm_delete_vm(h: Pointer?, id: Int): Int
    fun fm_clone_app(h: Pointer?, vmId: Int, pkg: String, label: String, flags: Int): Int
    fun fm_remove_app(h: Pointer?, vmId: Int, pkg: String): Int
    fun fm_state_json(h: Pointer?): Pointer?
    fun fm_save(h: Pointer?): Pointer?
    fun fm_load(text: String, maxVms: Int, ramBudgetMb: Int): Pointer?
    fun fm_last_error(h: Pointer?): Pointer?
    fun fm_string_free(s: Pointer?)
}

class FmException(val code: Int, message: String) : Exception(message)

/** Thin, safe wrapper. One instance owns one native manager. */
class NativeCore private constructor(private val lib: FmLib, private var handle: Pointer?) : AutoCloseable {

    companion object {
        // Force UTF-8 for String arguments, otherwise Polish letters in VM names can get mangled.
        private val lib: FmLib by lazy {
            System.setProperty("jna.encoding", "UTF-8")
            Native.load("free_master_core", FmLib::class.java)
        }

        fun create(maxVms: Int, ramBudgetMb: Int): NativeCore =
            NativeCore(lib, lib.fm_manager_new(maxVms, ramBudgetMb) ?: error("native init failed"))

        /** Returns null if [saved] is corrupt, so the caller can start fresh. */
        fun restore(saved: String, maxVms: Int, ramBudgetMb: Int): NativeCore? =
            lib.fm_load(saved, maxVms, ramBudgetMb)?.let { NativeCore(lib, it) }
    }

    private fun takeString(p: Pointer?): String? {
        if (p == null) return null
        return try { p.getString(0, "UTF-8") } finally { lib.fm_string_free(p) }
    }

    private fun check(code: Int) {
        if (code != 0) throw FmException(code, takeString(lib.fm_last_error(handle)) ?: "error $code")
    }

    fun createVm(
        name: String, android: Int = 11, ramMb: Int = 1536, storageMb: Int = 8192,
        maxFps: Int = 60, renderer: Int = 0, background: Boolean = false,
    ): Int {
        val out = IntByReference()
        check(lib.fm_create_vm(handle, name, android, ramMb, storageMb, maxFps, renderer, if (background) 1 else 0, out))
        return out.value
    }

    fun start(id: Int) = check(lib.fm_start(handle, id))
    fun stop(id: Int) = check(lib.fm_stop(handle, id))
    fun pause(id: Int) = check(lib.fm_pause(handle, id))
    fun resume(id: Int) = check(lib.fm_resume(handle, id))
    fun delete(id: Int) = check(lib.fm_delete_vm(handle, id))
    fun cloneApp(vmId: Int, pkg: String, label: String, flags: Int = 7) =
        check(lib.fm_clone_app(handle, vmId, pkg, label, flags))
    fun removeApp(vmId: Int, pkg: String) = check(lib.fm_remove_app(handle, vmId, pkg))

    fun state(): JSONObject = JSONObject(takeString(lib.fm_state_json(handle)) ?: "{}")
    fun save(): String? = takeString(lib.fm_save(handle))

    override fun close() {
        lib.fm_manager_free(handle)
        handle = null
    }
}
