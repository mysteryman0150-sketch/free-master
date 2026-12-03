package dev.freemaster

import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.SnapshotStateMap
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.freemaster.core.FmException
import dev.freemaster.core.HostSnapshot
import dev.freemaster.core.NativeCore
import kotlinx.coroutines.delay
import org.json.JSONObject
import java.io.File
import kotlin.math.roundToInt

/** What the settings dialog edits. [vmId] == null means "create a new VM". */
private class DialogSpec(val vmId: Int?, val name: String, val settings: Map<String, String>)

class MainActivity : ComponentActivity() {
    private lateinit var core: NativeCore
    private val stateFile get() = File(filesDir, "state.txt")

    /** Battery, heat and RAM as the phone reports them right now. */
    private fun host(): HostSnapshot {
        val mi = ActivityManager.MemoryInfo()
        (getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).getMemoryInfo(mi)

        val bat = registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val level = bat?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
        val scale = bat?.getIntExtra(BatteryManager.EXTRA_SCALE, -1) ?: -1
        val pct = if (level >= 0 && scale > 0) level * 100 / scale else 100
        val status = bat?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        val charging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
            status == BatteryManager.BATTERY_STATUS_FULL

        // 0 normal, 1 warm, 2 hot. Thermal status needs Android 10 (API 29).
        var thermal = 0
        if (Build.VERSION.SDK_INT >= 29) {
            val t = (getSystemService(Context.POWER_SERVICE) as PowerManager).currentThermalStatus
            thermal = when {
                t >= 3 -> 2
                t == 2 -> 1
                else -> 0
            }
        }
        return HostSnapshot(
            totalRamMb = (mi.totalMem / (1024 * 1024)).toInt(),
            cpuCores = Runtime.getRuntime().availableProcessors(),
            batteryPct = pct,
            charging = charging,
            thermal = thermal,
        )
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val h = host()
        // The core decides how much of the phone's RAM the VMs may share (half of it).
        val budgetMb = NativeCore.recommendedBudgetMb(h.totalRamMb)

        val saved = runCatching { stateFile.readText() }.getOrNull()
        core = (saved?.let { NativeCore.restore(it, maxVms = 8, ramBudgetMb = budgetMb) })
            ?: NativeCore.create(maxVms = 8, ramBudgetMb = budgetMb)
        runCatching { core.setHost(h) }

        setContent { MaterialTheme { Screen() } }
    }

    override fun onStop() {
        super.onStop()
        core.save()?.let { runCatching { stateFile.writeText(it) } }
    }

    override fun onDestroy() {
        core.close()
        super.onDestroy()
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun Screen() {
        var state by remember { mutableStateOf(core.state()) }
        var message by remember { mutableStateOf<String?>(null) }
        var dialog by remember { mutableStateOf<DialogSpec?>(null) }

        fun refresh() {
            state = core.state()
        }

        fun act(block: () -> Unit) {
            message = try { block(); null } catch (e: FmException) { e.message }
            refresh()
        }

        // Every few seconds: pass fresh battery/heat readings to the core and let it
        // pause VMs that have been idle for too long.
        LaunchedEffect(Unit) {
            while (true) {
                delay(5000)
                runCatching {
                    core.setHost(host())
                    core.tick(System.currentTimeMillis() / 1000)
                }
                refresh()
            }
        }

        Scaffold(
            topBar = { TopAppBar(title = { Text(stringResource(R.string.app_name)) }) },
            floatingActionButton = {
                ExtendedFloatingActionButton(onClick = {
                    val n = state.getJSONArray("vms").length() + 1
                    val initial = runCatching {
                        core.recommend(host(), NativeCore.PRESET_BALANCED, 11)
                    }.getOrDefault(emptyMap())
                    dialog = DialogSpec(null, "VM $n", initial)
                }) { Text(stringResource(R.string.add_vm)) }
            },
        ) { pad ->
            Column(Modifier.padding(pad).padding(16.dp)) {
                Text(stringResource(R.string.ram_used, state.optInt("ram_used_mb"), state.optInt("ram_budget_mb")))
                message?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                Spacer(Modifier.height(8.dp))
                val vms = state.getJSONArray("vms")
                if (vms.length() == 0) Text(stringResource(R.string.no_vms))
                LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items((0 until vms.length()).map { vms.getJSONObject(it) }, key = { it.getInt("id") }) { vm ->
                        VmCard(vm, ::act) { v ->
                            val o = v.getJSONObject("settings")
                            val s = o.keys().asSequence().associateWith { k -> o.getString(k) }
                            dialog = DialogSpec(v.getInt("id"), v.getString("name"), s)
                        }
                    }
                }
            }
        }

        dialog?.let { spec ->
            SettingsDialog(
                spec = spec,
                onDismiss = { dialog = null },
                onSave = { name, settings ->
                    try {
                        val id = spec.vmId
                        if (id == null) core.createVm(name, settings) else core.updateVm(id, settings)
                        dialog = null
                        refresh()
                        null
                    } catch (e: FmException) {
                        e.message ?: "error"
                    }
                },
            )
        }
    }

    @Composable
    private fun VmCard(vm: JSONObject, act: (() -> Unit) -> Unit, onSettings: (JSONObject) -> Unit) {
        val id = vm.getInt("id")
        val st = vm.getString("state")
        val s = vm.getJSONObject("settings")
        val fps = vm.getInt("effective_fps")
        val maxFps = vm.getInt("max_fps")
        val fpsText = if (fps != maxFps) "$maxFps→$fps" else "$fps"
        val cores = vm.getInt("effective_cores")
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp)) {
                Text(vm.getString("name"), style = MaterialTheme.typography.titleMedium)
                Text(
                    "Android ${s.getString("android")} · ${s.getString("ram_mb")} MB · $cores CPU · " +
                        "$fpsText FPS · ${s.getString("renderer")} · $st",
                )
                if (!vm.isNull("last_error")) Text(vm.getString("last_error"), color = MaterialTheme.colorScheme.error)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (st == "stopped" || st == "error")
                        TextButton({ act { core.start(id) } }) { Text(stringResource(R.string.start)) }
                    if (st == "running") TextButton({ act { core.pause(id) } }) { Text(stringResource(R.string.pause)) }
                    if (st == "paused") TextButton({ act { core.resume(id) } }) { Text(stringResource(R.string.resume)) }
                    if (st == "running" || st == "paused")
                        TextButton({ act { core.stop(id) } }) { Text(stringResource(R.string.stop)) }
                    if (st == "stopped" || st == "error") {
                        TextButton({ onSettings(vm) }) { Text(stringResource(R.string.settings)) }
                        TextButton({ act { core.delete(id) } }) { Text(stringResource(R.string.delete)) }
                    }
                }
            }
        }
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun SettingsDialog(
        spec: DialogSpec,
        onDismiss: () -> Unit,
        onSave: (String, Map<String, String>) -> String?,
    ) {
        var name by remember { mutableStateOf(spec.name) }
        val s = remember { mutableStateMapOf<String, String>().also { it.putAll(spec.settings) } }
        var error by remember { mutableStateOf<String?>(null) }

        fun applyPreset(preset: Int) {
            val android = s["android"]?.toIntOrNull() ?: 11
            runCatching { core.recommend(host(), preset, android) }.onSuccess { s.putAll(it) }
        }

        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(stringResource(R.string.settings)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (spec.vmId == null) {
                        OutlinedTextField(
                            value = name,
                            onValueChange = { name = it },
                            label = { Text(stringResource(R.string.name)) },
                            singleLine = true,
                        )
                    } else {
                        Text(spec.name, style = MaterialTheme.typography.titleMedium)
                    }

                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        OutlinedButton({ applyPreset(NativeCore.PRESET_BALANCED) }) { Text(stringResource(R.string.preset_balanced)) }
                        OutlinedButton({ applyPreset(NativeCore.PRESET_PERFORMANCE) }) { Text(stringResource(R.string.preset_performance)) }
                        OutlinedButton({ applyPreset(NativeCore.PRESET_BATTERY_SAVER) }) { Text(stringResource(R.string.preset_battery)) }
                    }

                    ChoiceRow(
                        stringResource(R.string.s_android), "android",
                        listOf("5", "7", "8", "9", "10", "11", "12", "13").map { it to "Android $it" }, s,
                    )
                    ChoiceRow(
                        stringResource(R.string.s_renderer), "renderer",
                        listOf("auto" to "Auto", "vulkan" to "Vulkan", "gles" to "OpenGL ES", "software" to "Software"), s,
                    )
                    SliderRow(stringResource(R.string.s_ram), "ram_mb", 512..8192, 256, "MB", s)
                    SliderRow(stringResource(R.string.s_cores), "cpu_cores", 1..8, 1, "", s)
                    ChoiceRow(
                        stringResource(R.string.s_cpu_priority), "cpu_priority",
                        listOf(
                            "low" to stringResource(R.string.opt_low),
                            "normal" to stringResource(R.string.opt_normal),
                            "high" to stringResource(R.string.opt_high),
                        ), s,
                    )
                    SliderRow(stringResource(R.string.s_fps), "max_fps", 15..144, 5, "FPS", s)
                    SliderRow(stringResource(R.string.s_width), "width", 320..2160, 20, "px", s)
                    SliderRow(stringResource(R.string.s_height), "height", 480..3840, 20, "px", s)
                    SliderRow(stringResource(R.string.s_dpi), "dpi", 120..640, 20, "", s)
                    SliderRow(stringResource(R.string.s_storage), "storage_limit_mb", 1024..65536, 1024, "MB", s)
                    ChoiceRow(
                        stringResource(R.string.s_network), "network",
                        listOf("nat" to stringResource(R.string.net_shared), "offline" to stringResource(R.string.net_offline)), s,
                    )
                    ChoiceRow(
                        stringResource(R.string.s_gps), "gps",
                        listOf("off" to stringResource(R.string.opt_off), "real" to stringResource(R.string.opt_real)), s,
                    )
                    SliderRow(stringResource(R.string.s_idle_pause), "auto_pause_idle_secs", 0..3600, 30, "s", s)
                    SliderRow(stringResource(R.string.s_battery_saver), "battery_saver_below_pct", 0..50, 5, "%", s)
                    SwitchRow(stringResource(R.string.s_thermal), "thermal_throttle", s)
                    SwitchRow(stringResource(R.string.s_trim), "trim_memory", s)
                    SwitchRow(stringResource(R.string.s_background), "background", s)
                    SwitchRow(stringResource(R.string.s_audio), "audio", s)
                    SwitchRow(stringResource(R.string.s_clipboard), "clipboard", s)
                    SwitchRow(stringResource(R.string.s_shared_folder), "shared_folder", s)
                    SwitchRow(stringResource(R.string.s_auto_start), "auto_start", s)

                    error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                }
            },
            confirmButton = {
                TextButton({ error = onSave(name, s.toMap()) }) { Text(stringResource(R.string.save)) }
            },
            dismissButton = {
                TextButton(onDismiss) { Text(stringResource(R.string.cancel)) }
            },
        )
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun ChoiceRow(
        label: String,
        key: String,
        options: List<Pair<String, String>>,
        s: SnapshotStateMap<String, String>,
    ) {
        Column {
            Text(label, style = MaterialTheme.typography.labelLarge)
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                options.forEach { (value, text) ->
                    FilterChip(selected = s[key] == value, onClick = { s[key] = value }, label = { Text(text) })
                }
            }
        }
    }

    @Composable
    private fun SliderRow(
        label: String,
        key: String,
        range: IntRange,
        step: Int,
        unit: String,
        s: SnapshotStateMap<String, String>,
    ) {
        val current = (s[key]?.toIntOrNull() ?: range.first).coerceIn(range.first, range.last)
        Column {
            Text("$label: $current $unit".trim(), style = MaterialTheme.typography.labelLarge)
            Slider(
                value = current.toFloat(),
                onValueChange = { v ->
                    val snapped = ((v - range.first) / step).roundToInt() * step + range.first
                    s[key] = snapped.coerceIn(range.first, range.last).toString()
                },
                valueRange = range.first.toFloat()..range.last.toFloat(),
            )
        }
    }

    @Composable
    private fun SwitchRow(label: String, key: String, s: SnapshotStateMap<String, String>) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(label, Modifier.weight(1f))
            Switch(checked = s[key] == "1", onCheckedChange = { s[key] = if (it) "1" else "0" })
        }
    }
}
