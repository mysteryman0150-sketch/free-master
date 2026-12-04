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
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.freemaster.core.FmException
import dev.freemaster.core.HostSnapshot
import dev.freemaster.core.NativeCore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

private sealed interface Dest {
    data object Home : Dest
    data class Library(val vmId: Int) : Dest
    data class Launch(val vmId: Int, val pkg: String) : Dest
}

private fun vmById(state: JSONObject, id: Int): JSONObject? {
    val a = state.getJSONArray("vms")
    for (i in 0 until a.length()) if (a.getJSONObject(i).getInt("id") == id) return a.getJSONObject(i)
    return null
}

private fun appOf(vm: JSONObject, pkg: String): JSONObject? {
    val a = vm.getJSONArray("apps")
    for (i in 0 until a.length()) if (a.getJSONObject(i).getString("package") == pkg) return a.getJSONObject(i)
    return null
}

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

    /** Starts the real app normally (no isolation yet). Returns false if it cannot be started. */
    private fun launchApp(pkg: String): Boolean {
        val intent = packageManager.getLaunchIntentForPackage(pkg) ?: return false
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return runCatching { startActivity(intent) }.isSuccess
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

        setContent {
            val dark = isSystemInDarkTheme()
            val ctx = LocalContext.current
            val scheme = when {
                Build.VERSION.SDK_INT >= 31 && dark -> dynamicDarkColorScheme(ctx)
                Build.VERSION.SDK_INT >= 31 -> dynamicLightColorScheme(ctx)
                dark -> darkColorScheme()
                else -> lightColorScheme()
            }
            MaterialTheme(colorScheme = scheme) { Screen() }
        }
    }

    override fun onStop() {
        super.onStop()
        core.save()?.let { runCatching { stateFile.writeText(it) } }
    }

    override fun onDestroy() {
        core.close()
        super.onDestroy()
    }

    /** The first VM, or a new "Games" VM tuned for performance if there is none yet. */
    private fun ensureVm(state: JSONObject): Int {
        val vms = state.getJSONArray("vms")
        if (vms.length() > 0) return vms.getJSONObject(0).getInt("id")
        val settings = core.recommend(host(), NativeCore.PRESET_PERFORMANCE, 11)
        return core.createVm(getString(R.string.default_vm_name), settings)
    }

    @Composable
    private fun Screen() {
        var state by remember { mutableStateOf(core.state()) }
        var hostState by remember { mutableStateOf(host()) }
        var message by remember { mutableStateOf<String?>(null) }
        var dialog by remember { mutableStateOf<DialogSpec?>(null) }
        var dest by remember { mutableStateOf<Dest>(Dest.Home) }
        var installed by remember { mutableStateOf<List<InstalledApp>?>(null) }
        var busy by remember { mutableStateOf(false) }
        val scope = rememberCoroutineScope()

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
                    hostState = host()
                    core.setHost(hostState)
                    core.tick(System.currentTimeMillis() / 1000)
                }
                refresh()
            }
        }

        // Load the phone's apps once, the first time the library is opened.
        LaunchedEffect(dest is Dest.Library) {
            if (dest is Dest.Library && installed == null) {
                installed = withContext(Dispatchers.Default) {
                    runCatching { loadLaunchableApps(packageManager, packageName) }.getOrDefault(emptyList())
                }
            }
        }

        BackHandler(enabled = dest != Dest.Home) {
            message = null
            dest = Dest.Home
        }

        when (val d = dest) {
            is Dest.Home -> HomeScreen(
                state = state,
                host = hostState,
                message = message,
                onAddVm = {
                    val n = state.getJSONArray("vms").length() + 1
                    val initial = runCatching {
                        core.recommend(host(), NativeCore.PRESET_BALANCED, 11)
                    }.getOrDefault(emptyMap())
                    dialog = DialogSpec(null, "VM $n", initial)
                },
                onFirstGame = { act { dest = Dest.Library(ensureVm(state)) } },
                onSettings = { v ->
                    val o = v.getJSONObject("settings")
                    val s = o.keys().asSequence().associateWith { k -> o.getString(k) }
                    dialog = DialogSpec(v.getInt("id"), v.getString("name"), s)
                },
                onDelete = { id -> act { core.delete(id) } },
                onAddApp = { id -> message = null; dest = Dest.Library(id) },
                onOpenApp = { id, pkg -> message = null; dest = Dest.Launch(id, pkg) },
            )

            is Dest.Library -> {
                val vm = vmById(state, d.vmId)
                val added = vm?.let { v ->
                    val a = v.getJSONArray("apps")
                    (0 until a.length()).map { a.getJSONObject(it).getString("package") }.toSet()
                } ?: emptySet()
                LibraryScreen(
                    apps = installed,
                    alreadyAdded = added,
                    message = message,
                    onAdd = { app -> act { core.cloneApp(d.vmId, app.pkg, app.label.trim().take(40)) } },
                    onBack = { message = null; dest = Dest.Home },
                )
            }

            is Dest.Launch -> {
                val vm = vmById(state, d.vmId)
                val app = vm?.let { appOf(it, d.pkg) }
                if (vm == null || app == null) {
                    LaunchedEffect(Unit) { dest = Dest.Home }
                } else {
                    LaunchScreen(
                        vm = vm,
                        app = app,
                        host = hostState,
                        message = message,
                        busy = busy,
                        onBack = { message = null; dest = Dest.Home },
                        onLaunchVm = {
                            busy = true
                            message = null
                            scope.launch {
                                val result = withContext(Dispatchers.IO) { VmEngine.launch(d.pkg, d.vmId) }
                                busy = false
                                message = result.exceptionOrNull()?.let {
                                    getString(R.string.vm_launch_failed, it.message ?: it.javaClass.simpleName)
                                }
                            }
                        },
                        onLaunchNormal = {
                            message = if (launchApp(d.pkg)) null else getString(R.string.launch_failed)
                        },
                        onFlags = { flags -> act { core.setAppIsolation(d.vmId, d.pkg, flags) } },
                        onRemove = {
                            act { core.removeApp(d.vmId, d.pkg) }
                            VmEngine.remove(d.pkg, d.vmId)
                            dest = Dest.Home
                        },
                    )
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
                onPreset = { preset, android -> runCatching { core.recommend(host(), preset, android) }.getOrNull() },
            )
        }
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun HomeScreen(
        state: JSONObject,
        host: HostSnapshot,
        message: String?,
        onAddVm: () -> Unit,
        onFirstGame: () -> Unit,
        onSettings: (JSONObject) -> Unit,
        onDelete: (Int) -> Unit,
        onAddApp: (Int) -> Unit,
        onOpenApp: (Int, String) -> Unit,
    ) {
        Scaffold(
            topBar = { TopAppBar(title = { Text(stringResource(R.string.app_name)) }) },
            floatingActionButton = {
                ExtendedFloatingActionButton(onClick = onAddVm) { Text(stringResource(R.string.add_vm)) }
            },
        ) { pad ->
            val vms = state.getJSONArray("vms")
            LazyColumn(
                Modifier.padding(pad),
                contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                item { StatusCard(state.optInt("ram_used_mb"), state.optInt("ram_budget_mb"), host) }
                item { InfoCard(stringResource(R.string.engine_notice)) }
                message?.let { item { Text(it, color = MaterialTheme.colorScheme.error) } }
                if (vms.length() == 0) item { EmptyCard(onFirstGame) }
                items((0 until vms.length()).map { vms.getJSONObject(it) }, key = { it.getInt("id") }) { vm ->
                    VmCard(vm, onSettings, onDelete, onAddApp, onOpenApp)
                }
                item { Spacer(Modifier.height(72.dp)) } // room for the button
            }
        }
    }

    @Composable
    private fun EmptyCard(onFirstGame: () -> Unit) {
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.empty_title), style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.empty_text), style = MaterialTheme.typography.bodyMedium)
                Button(onClick = onFirstGame) { Text(stringResource(R.string.add_first_game)) }
            }
        }
    }

    @Composable
    private fun VmCard(
        vm: JSONObject,
        onSettings: (JSONObject) -> Unit,
        onDelete: (Int) -> Unit,
        onAddApp: (Int) -> Unit,
        onOpenApp: (Int, String) -> Unit,
    ) {
        val id = vm.getInt("id")
        val s = vm.getJSONObject("settings")
        val fps = vm.getInt("effective_fps")
        val maxFps = vm.getInt("max_fps")
        val fpsText = if (fps != maxFps) "$maxFps→$fps" else "$fps"
        val apps = vm.getJSONArray("apps")

        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(vm.getString("name"), style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Android ${s.getString("android")} · ${s.getString("ram_mb")} MB · " +
                                "${vm.getInt("effective_cores")} CPU · $fpsText FPS · ${s.getString("renderer")}",
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    TextButton({ onSettings(vm) }) { Text(stringResource(R.string.settings)) }
                    TextButton({ onDelete(id) }) { Text(stringResource(R.string.delete)) }
                }
                if (apps.length() == 0) Text(stringResource(R.string.no_apps_in_vm), style = MaterialTheme.typography.bodySmall)
                LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    items((0 until apps.length()).map { apps.getJSONObject(it) }, key = { it.getString("package") }) { a ->
                        val pkg = a.getString("package")
                        Column(
                            Modifier.width(72.dp).clickable { onOpenApp(id, pkg) },
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            AppIcon(pkg, 56.dp)
                            Text(
                                a.getString("label"),
                                style = MaterialTheme.typography.labelSmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    item {
                        Column(
                            Modifier.width(72.dp).clickable { onAddApp(id) },
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Box(
                                Modifier.size(56.dp).background(MaterialTheme.colorScheme.secondaryContainer, RoundedCornerShape(14.dp)),
                                contentAlignment = Alignment.Center,
                            ) { Text("+", style = MaterialTheme.typography.headlineSmall) }
                            Text(stringResource(R.string.add_app), style = MaterialTheme.typography.labelSmall)
                        }
                    }
                }
            }
        }
    }
}
