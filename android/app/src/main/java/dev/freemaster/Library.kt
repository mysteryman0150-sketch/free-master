package dev.freemaster

import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

const val ROBLOX = "com.roblox.client"

data class InstalledApp(val pkg: String, val label: String, val isGame: Boolean)

/** Apps with a launcher icon, Roblox first, then games, then the rest alphabetically. */
fun loadLaunchableApps(pm: PackageManager, ownPackage: String): List<InstalledApp> {
    val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
    return pm.queryIntentActivities(intent, 0)
        .map { it.activityInfo.applicationInfo }
        .distinctBy { it.packageName }
        .filter { it.packageName != ownPackage }
        .map {
            InstalledApp(
                pkg = it.packageName,
                label = pm.getApplicationLabel(it).toString(),
                isGame = it.category == ApplicationInfo.CATEGORY_GAME,
            )
        }
        .sortedWith(
            compareByDescending<InstalledApp> { it.pkg == ROBLOX }
                .thenByDescending { it.isGame }
                .thenBy { it.label.lowercase() },
        )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LibraryScreen(
    apps: List<InstalledApp>?, // null while loading
    alreadyAdded: Set<String>,
    message: String?,
    onAdd: (InstalledApp) -> Unit,
    onBack: () -> Unit,
) {
    var query by remember { mutableStateOf("") }
    // Start on "Games" only if the phone actually reports some; otherwise show everything.
    var gamesOnly by remember(apps) { mutableStateOf(apps?.any { it.isGame } == true) }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.library_title)) },
                navigationIcon = { TextButton(onClick = onBack) { Text(stringResource(R.string.back)) } },
            )
        },
    ) { pad ->
        Column(Modifier.padding(pad).padding(horizontal = 16.dp)) {
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                label = { Text(stringResource(R.string.library_search)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = gamesOnly,
                    onClick = { gamesOnly = true },
                    label = { Text(stringResource(R.string.filter_games)) },
                )
                FilterChip(
                    selected = !gamesOnly,
                    onClick = { gamesOnly = false },
                    label = { Text(stringResource(R.string.filter_all)) },
                )
            }
            message?.let { Text(it, color = MaterialTheme.colorScheme.error) }

            if (apps == null) {
                Box(Modifier.fillMaxWidth().padding(32.dp), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator()
                }
            } else {
                val shown = apps.filter {
                    (!gamesOnly || it.isGame || it.pkg == ROBLOX) && it.label.contains(query, ignoreCase = true)
                }
                LazyColumn {
                    items(shown, key = { it.pkg }) { app ->
                        Row(
                            Modifier.fillMaxWidth().padding(vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            AppIcon(app.pkg, 48.dp)
                            Column(Modifier.weight(1f)) {
                                Text(
                                    app.label,
                                    style = MaterialTheme.typography.bodyLarge,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                if (app.pkg == ROBLOX) {
                                    Text(
                                        stringResource(R.string.recommended),
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.primary,
                                    )
                                } else {
                                    Text(
                                        app.pkg,
                                        style = MaterialTheme.typography.labelSmall,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            if (app.pkg in alreadyAdded) {
                                OutlinedButton(onClick = {}, enabled = false) { Text(stringResource(R.string.added)) }
                            } else {
                                Button(onClick = { onAdd(app) }) { Text(stringResource(R.string.add)) }
                            }
                        }
                    }
                }
            }
        }
    }
}
