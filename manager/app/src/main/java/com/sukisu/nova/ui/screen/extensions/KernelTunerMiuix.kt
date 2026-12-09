package com.sukisu.nova.ui.screen.extensions

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.sukisu.nova.R
import com.sukisu.nova.ui.component.miuix.AppScaffold
import com.sukisu.nova.ui.theme.LocalBackgroundImagePath
import com.sukisu.nova.ui.theme.LocalEnableBlur
import com.sukisu.nova.ui.util.BlurredBar
import com.sukisu.nova.ui.util.rememberBlurBackdrop
import top.yukonga.miuix.kmp.basic.*
import top.yukonga.miuix.kmp.blur.layerBackdrop
import top.yukonga.miuix.kmp.icon.MiuixIcons
import top.yukonga.miuix.kmp.icon.extended.Back
import top.yukonga.miuix.kmp.preference.SwitchPreference
import top.yukonga.miuix.kmp.theme.MiuixTheme
import top.yukonga.miuix.kmp.window.WindowDialog

@Composable
internal fun KernelTunerMiuix(s: KernelTunerState, a: KernelTunerActions) {
    val scroll = MiuixScrollBehavior()
    val hasCustomBackground = LocalBackgroundImagePath.current.isNotEmpty()
    val backdrop = rememberBlurBackdrop(LocalEnableBlur.current)
    val barColor = if (backdrop != null || hasCustomBackground) Color.Transparent else MiuixTheme.colorScheme.surface
    AppScaffold(topBar = {
        BlurredBar(backdrop) {
            TopAppBar(
                title = stringResource(R.string.extension_kernel_tuner_title),
                color = barColor,
                navigationIcon = {
                    IconButton(onClick = a.onBack) {
                        val layoutDirection = LocalLayoutDirection.current
                        Icon(
                            modifier = Modifier.graphicsLayer {
                                if (layoutDirection == LayoutDirection.Rtl) scaleX = -1f
                            },
                            imageVector = MiuixIcons.Back,
                            contentDescription = null,
                            tint = MiuixTheme.colorScheme.onBackground,
                        )
                    }
                },
                scrollBehavior = scroll,
            )
        }
    }) { padding ->
        Column(
            Modifier
                .then(if (backdrop != null) Modifier.layerBackdrop(backdrop) else Modifier)
                .fillMaxSize().nestedScroll(scroll.nestedScrollConnection)
                .verticalScroll(rememberScrollState())
                .padding(padding).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (s.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            s.probe?.let { p ->
                Card(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(R.string.kernel_tuner_status), style = MiuixTheme.textStyles.title4,
                            color = MiuixTheme.colorScheme.primary)
                        Text(
                            stringResource(if (p.supported) R.string.kernel_tuner_supported else R.string.kernel_tuner_unsupported),
                            color = if (p.supported) MiuixTheme.colorScheme.onSurface else MiuixTheme.colorScheme.error,
                        )
                        if (p.supported) {
                            Text(stringResource(R.string.kernel_tuner_blocked_count, p.blocked), style = MiuixTheme.textStyles.body2,
                                color = MiuixTheme.colorScheme.onSurfaceVariantSummary)
                        }
                    }
                }
            }
            s.error?.let { Text(it, color = MiuixTheme.colorScheme.error) }
            if (s.applied) Text(stringResource(R.string.kernel_tuner_applied), color = MiuixTheme.colorScheme.primary)
            if (s.categories.size > 1) {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    MiuixChip(stringResource(R.string.kernel_tuner_cat_all), s.category == null) { a.onCategory(null) }
                    s.categories.forEach { c -> MiuixChip(tunerCategoryTitle(c), s.category == c) { a.onCategory(c) } }
                }
            }
            s.visibleGroups.forEach { group ->
                Column {
                    SmallTitle(tunerGroupTitle(group))
                    Card(Modifier.fillMaxWidth()) {
                        group.tunables.forEach { t -> MiuixTunableRow(t, enabled = !s.busy) { a.onEdit(t) } }
                    }
                }
            }
            if (s.loaded && s.probe?.groups.isNullOrEmpty()) Text(stringResource(R.string.kernel_tuner_empty))
            if (s.loaded) {
                TextButton(stringResource(R.string.kernel_tuner_reset_all), a.onResetAll, enabled = !s.busy,
                    modifier = Modifier.fillMaxWidth())
                Text(stringResource(R.string.kernel_tuner_reset_hint), style = MiuixTheme.textStyles.body2,
                    color = MiuixTheme.colorScheme.onSurfaceVariantSummary)
            }
            Spacer(Modifier.height(16.dp))
        }
    }
    s.edit?.let { MiuixTunerEditDialog(it, s.probe?.supported == true, a) }
}

@Composable
private fun MiuixChip(text: String, selected: Boolean, onClick: () -> Unit) {
    TextButton(
        text, onClick,
        colors = if (selected) ButtonDefaults.textButtonColorsPrimary() else ButtonDefaults.textButtonColors(),
    )
}

@Composable
private fun MiuixTunableRow(t: Tunable, enabled: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(enabled = enabled && t.editable, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(tunerLabel(t.name))
            if (t.saved) {
                Text(stringResource(R.string.kernel_tuner_badge_boot), style = MiuixTheme.textStyles.footnote1,
                    color = MiuixTheme.colorScheme.primary)
            }
        }
        if (t.locked) {
            Icon(Icons.Rounded.Lock, contentDescription = stringResource(R.string.kernel_tuner_lock),
                Modifier.size(16.dp), tint = MiuixTheme.colorScheme.primary)
            Spacer(Modifier.width(4.dp))
        }
        Text(formatTunerValue(t.value, t.unit), color = MiuixTheme.colorScheme.onSurfaceVariantSummary,
            maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 160.dp))
    }
}

@Composable
private fun MiuixTunerEditDialog(e: TunerEdit, supported: Boolean, a: KernelTunerActions) {
    val t = e.tunable
    WindowDialog(
        show = true,
        title = tunerLabel(t.name),
        summary = t.path,
        onDismissRequest = a.onDismissEdit,
        content = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                when (t.kind) {
                    TunableKind.Choice -> Column(Modifier.heightIn(max = 280.dp).verticalScroll(rememberScrollState())) {
                        t.options.forEach { option ->
                            Row(
                                Modifier.fillMaxWidth().clickable { a.onEditValue(option) }.padding(vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(formatTunerValue(option, t.unit), Modifier.weight(1f),
                                    color = if (option == e.value) MiuixTheme.colorScheme.primary else MiuixTheme.colorScheme.onSurface)
                                if (option == e.value) {
                                    Icon(Icons.Rounded.Check, contentDescription = null, tint = MiuixTheme.colorScheme.primary)
                                }
                            }
                        }
                    }
                    TunableKind.Int -> {
                        TextField(e.value, a.onEditValue, singleLine = true, modifier = Modifier.fillMaxWidth(),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                        t.rangeHint()?.let {
                            Text(it, style = MiuixTheme.textStyles.body2,
                                color = if (e.valid) MiuixTheme.colorScheme.onSurfaceVariantSummary else MiuixTheme.colorScheme.error)
                        }
                    }
                    TunableKind.Info -> Unit
                }
                SwitchPreference(
                    title = stringResource(R.string.kernel_tuner_lock),
                    summary = stringResource(if (supported) R.string.kernel_tuner_lock_summary else R.string.kernel_tuner_lock_unavailable),
                    checked = e.lock && supported, onCheckedChange = a.onEditLock, enabled = supported,
                )
                SwitchPreference(
                    title = stringResource(R.string.kernel_tuner_save),
                    summary = stringResource(R.string.kernel_tuner_save_summary),
                    checked = e.save, onCheckedChange = a.onEditSave,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    if (t.locked || t.saved) {
                        TextButton(stringResource(R.string.kernel_tuner_forget), a.onForget, Modifier.weight(1f))
                    }
                    TextButton(stringResource(android.R.string.cancel), a.onDismissEdit, Modifier.weight(1f))
                    TextButton(stringResource(R.string.kernel_tuner_apply), a.onApply, Modifier.weight(1f),
                        enabled = e.valid, colors = ButtonDefaults.textButtonColorsPrimary())
                }
            }
        },
    )
}
