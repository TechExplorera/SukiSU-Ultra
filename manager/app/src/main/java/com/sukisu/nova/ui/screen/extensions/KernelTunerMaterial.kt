package com.sukisu.nova.ui.screen.extensions

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sukisu.nova.R
import com.sukisu.nova.ui.component.material.ExpressiveScaffold
import com.sukisu.nova.ui.component.material.TopBarBackButton
import com.sukisu.nova.ui.component.material.expressiveTopAppBarColors
import com.sukisu.nova.ui.theme.backgroundAwareColor

@Composable
internal fun KernelTunerMaterial(s: KernelTunerState, a: KernelTunerActions) {
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    ExpressiveScaffold(
        topBar = {
            LargeFlexibleTopAppBar(
                title = { Text(stringResource(R.string.extension_kernel_tuner_title)) },
                navigationIcon = { TopBarBackButton(onClick = a.onBack) },
                actions = {
                    IconButton(onClick = a.onReload, enabled = !s.busy) {
                        Icon(Icons.Rounded.Refresh, contentDescription = stringResource(R.string.refresh))
                    }
                },
                colors = expressiveTopAppBarColors(), scrollBehavior = scroll,
            )
        },
    ) { padding ->
        Column(
            Modifier.fillMaxSize().padding(padding).nestedScroll(scroll.nestedScrollConnection)
                .verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (s.busy) LinearWavyProgressIndicator(Modifier.fillMaxWidth())
            s.probe?.let { TunerStatusMaterial(it) }
            s.error?.let {
                Surface(shape = MaterialTheme.shapes.medium, color = MaterialTheme.colorScheme.errorContainer) {
                    Text(it, Modifier.fillMaxWidth().padding(12.dp), color = MaterialTheme.colorScheme.onErrorContainer)
                }
            }
            if (s.applied) {
                Text(stringResource(R.string.kernel_tuner_applied), color = MaterialTheme.colorScheme.primary,
                    style = MaterialTheme.typography.bodyMedium)
            }
            if (s.categories.size > 1) {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(s.category == null, { a.onCategory(null) },
                        label = { Text(stringResource(R.string.kernel_tuner_cat_all)) })
                    s.categories.forEach { c ->
                        FilterChip(s.category == c, { a.onCategory(c) }, label = { Text(tunerCategoryTitle(c)) })
                    }
                }
            }
            s.visibleGroups.forEach { group -> TunerGroupMaterial(group, enabled = !s.busy, onEdit = a.onEdit) }
            if (s.loaded && s.probe?.groups.isNullOrEmpty()) {
                Text(stringResource(R.string.kernel_tuner_empty), style = MaterialTheme.typography.bodyMedium)
            }
            if (s.loaded) {
                OutlinedButton(a.onResetAll, enabled = !s.busy, modifier = Modifier.fillMaxWidth()) {
                    Icon(Icons.Rounded.RestartAlt, contentDescription = null)
                    Spacer(Modifier.width(8.dp))
                    Text(stringResource(R.string.kernel_tuner_reset_all))
                }
                Text(stringResource(R.string.kernel_tuner_reset_hint), style = MaterialTheme.typography.bodySmall)
            }
            Spacer(Modifier.height(16.dp))
        }
    }
    s.edit?.let { TunerEditDialogMaterial(it, s.probe?.supported == true, a) }
}

@Composable
private fun TunerStatusMaterial(p: TunerProbe) {
    TunerSectionMaterial(stringResource(R.string.kernel_tuner_status)) {
        Text(
            stringResource(if (p.supported) R.string.kernel_tuner_supported else R.string.kernel_tuner_unsupported),
            style = MaterialTheme.typography.bodyMedium,
            color = if (p.supported) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.error,
        )
        if (p.supported) {
            Text(stringResource(R.string.kernel_tuner_blocked_count, p.blocked), style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun TunerSectionMaterial(title: String, content: @Composable ColumnScope.() -> Unit) {
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = backgroundAwareColor(MaterialTheme.colorScheme.surfaceContainerLow),
        contentColor = MaterialTheme.colorScheme.onSurface,
    ) {
        Column(Modifier.fillMaxWidth().padding(vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(title, Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.primary)
            Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) { content() }
        }
    }
}

@Composable
private fun TunerGroupMaterial(group: TunableGroup, enabled: Boolean, onEdit: (Tunable) -> Unit) {
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = backgroundAwareColor(MaterialTheme.colorScheme.surfaceContainerLow),
        contentColor = MaterialTheme.colorScheme.onSurface,
    ) {
        Column(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
            Text(tunerGroupTitle(group), Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
                style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
            group.tunables.forEach { t ->
                Row(
                    Modifier.fillMaxWidth()
                        .clickable(enabled = enabled && t.editable) { onEdit(t) }
                        .padding(horizontal = 20.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(tunerLabel(t.name), style = MaterialTheme.typography.bodyLarge)
                        if (t.saved) {
                            Text(stringResource(R.string.kernel_tuner_badge_boot), style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.tertiary)
                        }
                    }
                    if (t.locked) {
                        Icon(Icons.Rounded.Lock, contentDescription = stringResource(R.string.kernel_tuner_lock),
                            Modifier.size(18.dp).padding(end = 4.dp), tint = MaterialTheme.colorScheme.primary)
                    }
                    Text(formatTunerValue(t.value, t.unit), style = MaterialTheme.typography.bodyMedium,
                        color = if (t.editable) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 160.dp))
                }
            }
        }
    }
}

@Composable
private fun TunerEditDialogMaterial(e: TunerEdit, supported: Boolean, a: KernelTunerActions) {
    val t = e.tunable
    AlertDialog(
        onDismissRequest = a.onDismissEdit,
        title = { Text(tunerLabel(t.name)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(t.path, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                when (t.kind) {
                    TunableKind.Choice -> Column(Modifier.heightIn(max = 280.dp).verticalScroll(rememberScrollState())) {
                        t.options.forEach { option ->
                            Row(
                                Modifier.fillMaxWidth()
                                    .selectable(option == e.value, role = Role.RadioButton) { a.onEditValue(option) }
                                    .padding(vertical = 4.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                RadioButton(selected = option == e.value, onClick = null)
                                Spacer(Modifier.width(8.dp))
                                Text(formatTunerValue(option, t.unit))
                            }
                        }
                    }
                    TunableKind.Int -> OutlinedTextField(
                        e.value, a.onEditValue, singleLine = true, isError = !e.valid,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        supportingText = t.rangeHint()?.let { { Text(it) } },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    TunableKind.Info -> Unit
                }
                TunerSwitchRow(stringResource(R.string.kernel_tuner_lock),
                    stringResource(if (supported) R.string.kernel_tuner_lock_summary else R.string.kernel_tuner_lock_unavailable),
                    e.lock, a.onEditLock, enabled = supported)
                TunerSwitchRow(stringResource(R.string.kernel_tuner_save), stringResource(R.string.kernel_tuner_save_summary),
                    e.save, a.onEditSave, enabled = true)
            }
        },
        confirmButton = { TextButton(a.onApply, enabled = e.valid) { Text(stringResource(R.string.kernel_tuner_apply)) } },
        dismissButton = {
            Row {
                if (t.locked || t.saved) {
                    TextButton(a.onForget) { Text(stringResource(R.string.kernel_tuner_forget)) }
                }
                TextButton(a.onDismissEdit) { Text(stringResource(android.R.string.cancel)) }
            }
        },
    )
}

@Composable
private fun TunerSwitchRow(title: String, summary: String, checked: Boolean, onChange: (Boolean) -> Unit, enabled: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(summary, style = MaterialTheme.typography.bodySmall)
        }
        Switch(checked && enabled, onChange, enabled = enabled)
    }
}
