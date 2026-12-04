package dev.freemaster

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.SnapshotStateMap
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import dev.freemaster.core.HostSnapshot
import dev.freemaster.core.NativeCore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** What the settings dialog edits. [vmId] == null means "create a new VM". */
internal class DialogSpec(val vmId: Int?, val name: String, val settings: Map<String, String>)

@Composable
internal fun Pill(text: String) {
    Surface(
        shape = RoundedCornerShape(50),
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
    ) {
        Text(text, Modifier.padding(horizontal = 12.dp, vertical = 6.dp), style = MaterialTheme.typography.labelMedium)
    }
}

/** A tinted card with one message. [warning] uses the error colours, otherwise a calm accent. */
@Composable
internal fun InfoCard(text: String, warning: Boolean = false) {
    val container = if (warning) MaterialTheme.colorScheme.errorContainer else MaterialTheme.colorScheme.tertiaryContainer
    val content = if (warning) MaterialTheme.colorScheme.onErrorContainer else MaterialTheme.colorScheme.onTertiaryContainer
    Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = container, contentColor = content)) {
        Text(text, Modifier.padding(16.dp), style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
internal fun StatusCard(usedMb: Int, budgetMb: Int, host: HostSnapshot) {
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.ram_budget_title), style = MaterialTheme.typography.titleSmall)
            LinearProgressIndicator(
                progress = { if (budgetMb > 0) (usedMb.toFloat() / budgetMb).coerceIn(0f, 1f) else 0f },
                modifier = Modifier.fillMaxWidth(),
            )
            Text(stringResource(R.string.ram_used, usedMb, budgetMb), style = MaterialTheme.typography.bodyMedium)
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Pill(stringResource(R.string.host_battery, host.batteryPct))
                Pill(
                    stringResource(
                        when (host.thermal) {
                            0 -> R.string.host_temp_normal
                            1 -> R.string.host_temp_warm
                            else -> R.string.host_temp_hot
                        },
                    ),
                )
            }
        }
    }
}

/** Icon of an installed app, loaded off the main thread. Shows a grey square if unavailable. */
@Composable
internal fun AppIcon(pkg: String, size: Dp, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val icon by produceState<ImageBitmap?>(null, pkg) {
        value = withContext(Dispatchers.Default) {
            runCatching {
                context.packageManager.getApplicationIcon(pkg).toBitmap(128, 128).asImageBitmap()
            }.getOrNull()
        }
    }
    val bmp = icon
    if (bmp != null) {
        Image(bitmap = bmp, contentDescription = null, modifier = modifier.size(size))
    } else {
        Box(modifier.size(size).background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(12.dp)))
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SettingsDialog(
    spec: DialogSpec,
    onDismiss: () -> Unit,
    onSave: (String, Map<String, String>) -> String?,
    onPreset: (preset: Int, android: Int) -> Map<String, String>?,
) {
    var name by remember { mutableStateOf(spec.name) }
    val s = remember { mutableStateMapOf<String, String>().also { it.putAll(spec.settings) } }
    var error by remember { mutableStateOf<String?>(null) }

    fun applyPreset(preset: Int) {
        val android = s["android"]?.toIntOrNull() ?: 11
        onPreset(preset, android)?.let { s.putAll(it) }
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

@Composable
internal fun ChoiceRow(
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
internal fun SliderRow(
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
internal fun SwitchRow(label: String, key: String, s: SnapshotStateMap<String, String>) {
    SettingSwitch(label, s[key] == "1") { s[key] = if (it) "1" else "0" }
}

@Composable
internal fun SettingSwitch(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(label, Modifier.weight(1f))
        Switch(checked = checked, onCheckedChange = onChange)
    }
}
