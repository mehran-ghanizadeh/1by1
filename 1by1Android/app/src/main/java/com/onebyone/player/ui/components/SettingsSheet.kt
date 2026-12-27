package com.onebyone.player.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.material3.DropdownMenu
import com.onebyone.player.ui.theme.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.onebyone.player.model.NotificationArtworkMode
import com.onebyone.player.model.ListItemHeight
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.ui.theme.LocalOneByOnePalette
import com.onebyone.player.ui.theme.OneByOneFonts
import com.onebyone.player.ui.theme.OneByOneThemes
import com.onebyone.player.ui.cassette.CassetteShellColor
import kotlin.math.roundToInt

/**
 * Options page laid out like 1by1Rust render_settings():
 * full-page bg, back arrow + "Options" title, left category sidebar with right border,
 * content pane with section labels, segmented System/Dark/Light row, two-column theme
 * colour dropdowns, zoom and item-height steppers with percentage and Reset.
 */
@Composable
fun SettingsSheet(
    settings: PlayerSettings,
    hasStoragePermission: Boolean,
    onSelectTheme: (String) -> Unit,
    onSelectEnglishFont: (String) -> Unit,
    onSelectPersianFont: (String) -> Unit,
    onUiScaleChange: (Float) -> Unit,
    onListItemHeightChange: (Int) -> Unit = {},
    onOpenStorageRoot: () -> Unit,
    onRequestStoragePermission: () -> Unit,
    onPickSoundFont: () -> Unit,
    onResetSoundFont: () -> Unit,
    onSelectCassetteShell: (String) -> Unit = {},
    onSelectNotificationArtwork: (NotificationArtworkMode) -> Unit = {},
    onToggleLockscreenCassette: (Boolean) -> Unit = {},
    onToggleAmoledCassetteBg: (Boolean) -> Unit = {},
    onToggleHeadsetAutoPlay: (Boolean) -> Unit = {},
    onExitApp: () -> Unit = {},
    onDismiss: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    val systemDark = isSystemInDarkTheme()
    var selectedTab by remember { mutableIntStateOf(0) }
    val tabs = listOf(
        Triple("Display", "Display", WinIcons.Sun),
        Triple("Font", "Font", WinIcons.Font),
        Triple("Folder & MIDI", "Audio", WinIcons.Audio),
        Triple("Integration", "Integration", WinIcons.Integration),
    )

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .flatClickable { }
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(10.dp),
    ) {
        // header: back + Options
        Row(
            modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(28.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .flatClickable(onClick = onDismiss),
                contentAlignment = Alignment.Center,
            ) {
                WinIcon(WinIcons.Back, palette.fg, 16.dp, contentDescription = "Back")
            }
            Text(
                text = "Options",
                color = palette.fg,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(start = 6.dp),
            )
        }

        Row(modifier = Modifier.fillMaxWidth().weight(1f)) {
            // sidebar
            Column(
                modifier = Modifier
                    .width(104.dp)
                    .fillMaxHeight()
                    .padding(end = 6.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                tabs.forEachIndexed { idx, tab ->
                    val selected = idx == selectedTab
                    val color = if (selected) palette.accent else palette.fg
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(30.dp)
                            .clip(RoundedCornerShape(4.dp))
                            .then(if (selected) Modifier.background(palette.accent.copy(alpha = 0.22f)) else Modifier)
                            .flatClickable { selectedTab = idx }
                            .padding(horizontal = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        WinIcon(tab.third, color, 15.dp)
                        Text(
                            text = tab.second,
                            color = color,
                            fontSize = 12.5.sp,
                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            Box(Modifier.width(1.dp).fillMaxHeight().background(palette.subtle))

            Column(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .padding(start = 8.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = tabs[selectedTab].first,
                    color = palette.fg,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(bottom = 4.dp),
                )
                when (selectedTab) {
                    0 -> DisplaySection(
                        settings = settings,
                        systemDark = systemDark,
                        onSelectTheme = onSelectTheme,
                        onUiScaleChange = onUiScaleChange,
                        onListItemHeightChange = onListItemHeightChange,
                        onSelectCassetteShell = onSelectCassetteShell,
                        onSelectNotificationArtwork = onSelectNotificationArtwork,
                        onToggleLockscreenCassette = onToggleLockscreenCassette,
                        onToggleAmoledCassetteBg = onToggleAmoledCassetteBg,
                    )
                    1 -> FontSection(settings, onSelectEnglishFont, onSelectPersianFont)
                    2 -> FolderMidiSection(
                        settings = settings,
                        hasStoragePermission = hasStoragePermission,
                        onToggleHeadsetAutoPlay = onToggleHeadsetAutoPlay,
                        onOpenStorageRoot = { onDismiss(); onOpenStorageRoot() },
                        onRequestStoragePermission = { onDismiss(); onRequestStoragePermission() },
                        onPickSoundFont = { onDismiss(); onPickSoundFont() },
                        onResetSoundFont = onResetSoundFont,
                    )
                    else -> IntegrationSection(onExitApp = onExitApp)
                }
            }
        }
    }
}

@Composable
private fun SectionLabel(text: String) {
    val palette = LocalOneByOnePalette.current
    Text(text, color = palette.fg.copy(alpha = 0.7f), fontSize = 12.5.sp)
}

@Composable
private fun DisplaySection(
    settings: PlayerSettings,
    systemDark: Boolean,
    onSelectTheme: (String) -> Unit,
    onUiScaleChange: (Float) -> Unit,
    onListItemHeightChange: (Int) -> Unit = {},
    onSelectCassetteShell: (String) -> Unit = {},
    onSelectNotificationArtwork: (NotificationArtworkMode) -> Unit = {},
    onToggleLockscreenCassette: (Boolean) -> Unit = {},
    onToggleAmoledCassetteBg: (Boolean) -> Unit = {},
) {
    val palette = LocalOneByOnePalette.current
    val current = OneByOneThemes.sanitizeName(settings.themeName)

    SectionLabel("Theme")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
            .padding(2.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        listOf("System" to null, "Dark" to WinIcons.Moon, "Light" to WinIcons.Sun).forEach { (value, icon) ->
            val selected = current == value
            val color = if (selected) palette.accent else palette.fg
            Row(
                modifier = Modifier
                    .weight(1f)
                    .height(28.dp)
                    .clip(RoundedCornerShape(3.dp))
                    .then(if (selected) Modifier.background(palette.accent.copy(alpha = 0.25f)) else Modifier)
                    .flatClickable { onSelectTheme(value) },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally),
            ) {
                if (icon != null) WinIcon(icon, color, 14.dp)
                Text(value, color = color, fontSize = 13.sp, maxLines = 1)
            }
        }
    }

    Spacer(Modifier.height(4.dp))
    // Colour themes: label on the left, compact dropdown trigger on the right.
    val named = OneByOneThemes.CATALOG.drop(3)
    val namedSelected = named.firstOrNull { it.name == current }
    ColourDropdownRow(
        label = "Colour themes",
        selectedName = namedSelected?.name ?: current,
        selectedSwatch = { ThemeSwatchDot(OneByOneThemes.resolve(current, systemDark)) },
    ) { close ->
        named.forEach { entry ->
            ColourDropdownItem(
                name = entry.name,
                selected = current == entry.name,
                swatch = { ThemeSwatchDot(OneByOneThemes.resolve(entry.name, systemDark)) },
                onClick = {
                    close()
                    onSelectTheme(entry.name)
                },
            )
        }
    }

    Spacer(Modifier.height(4.dp))
    CassetteShellSelector(settings.cassetteShell, onSelectCassetteShell)

    Spacer(Modifier.height(8.dp))
    SectionLabel("Notification artwork")
    NotificationArtworkSelectorRow(settings.notificationArtwork, onSelectNotificationArtwork)

    Spacer(Modifier.height(8.dp))
    SettingsToggleRow(
        title = "Lockscreen cassette",
        subtitle = "Show animated cassette over the lockscreen while playing",
        checked = settings.lockscreenCassette,
        onCheckedChange = onToggleLockscreenCassette,
    )
    SettingsToggleRow(
        title = "AMOLED black background",
        subtitle = "Pure black (#000000) background in fullscreen cassette view",
        checked = settings.amoledCassetteBg,
        onCheckedChange = onToggleAmoledCassetteBg,
    )

    Spacer(Modifier.height(8.dp))
    val scale = settings.uiScale.coerceIn(0.8f, 1.4f)
    val scalePct = (scale * 100f).roundToInt()
    PercentStepperRow(
        label = "Display zoom",
        percent = scalePct,
        canDecrease = scalePct > 80,
        canIncrease = scalePct < 140,
        onDecrease = {
            // 5 % steps, same as the former slider.
            val next = (((scale * 20f).roundToInt() - 1) / 20f).coerceIn(0.8f, 1.4f)
            if (next != scale) onUiScaleChange(next)
        },
        onIncrease = {
            val next = (((scale * 20f).roundToInt() + 1) / 20f).coerceIn(0.8f, 1.4f)
            if (next != scale) onUiScaleChange(next)
        },
        onReset = { onUiScaleChange(1.0f) },
    )

    val itemPct = ListItemHeight.sanitize(settings.listItemHeightPct)
    PercentStepperRow(
        label = "Item height",
        percent = itemPct,
        canDecrease = itemPct > ListItemHeight.MIN,
        canIncrease = itemPct < ListItemHeight.MAX,
        onDecrease = { onListItemHeightChange((itemPct - ListItemHeight.STEP).coerceAtLeast(ListItemHeight.MIN)) },
        onIncrease = { onListItemHeightChange((itemPct + ListItemHeight.STEP).coerceAtMost(ListItemHeight.MAX)) },
        onReset = { onListItemHeightChange(ListItemHeight.DEFAULT) },
    )
}

@Composable
private fun FontSection(
    settings: PlayerSettings,
    onSelectEnglishFont: (String) -> Unit,
    onSelectPersianFont: (String) -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    FontDropdownRow("English font", settings.englishFont, OneByOneFonts.ENGLISH_OPTIONS, onSelectEnglishFont)
    FontDropdownRow("Persian / Arabic font", settings.persianFont, OneByOneFonts.PERSIAN_OPTIONS, onSelectPersianFont)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .background(palette.subtle.copy(alpha = 0.16f))
            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
            .padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Text("Preview", color = palette.fg.copy(alpha = 0.6f), fontSize = 11.sp)
        Text("1by1 Player — صدای موسیقی فارسی 123", color = palette.fg, fontSize = 14.sp)
        Text(
            "نمونه متن فارسی با فونت انتخابی: شب‌های تهران",
            color = palette.fg.copy(alpha = 0.82f),
            fontSize = 13.sp,
        )
    }
}

@Composable
private fun FontDropdownRow(
    label: String,
    selected: String,
    options: List<String>,
    onSelect: (String) -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    var expanded by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        SectionLabel(label)
        Box {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(28.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .border(1.dp, if (expanded) palette.accent else palette.subtle, RoundedCornerShape(4.dp))
                    .flatClickable { expanded = !expanded }
                    .padding(start = 8.dp, end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(selected, color = palette.fg, fontSize = 12.5.sp, modifier = Modifier.weight(1f), maxLines = 1)
                WinIcon(WinIcons.ChevronDown, palette.fg, 12.dp)
            }
        }
        if (expanded) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(6.dp))
                    .background(palette.bg)
                    .border(1.dp, palette.subtle, RoundedCornerShape(6.dp))
                    .padding(4.dp),
            ) {
                options.forEach { opt ->
                    val sel = opt == selected
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(26.dp)
                            .clip(RoundedCornerShape(4.dp))
                            .then(if (sel) Modifier.background(palette.accent.copy(alpha = 0.18f)) else Modifier)
                            .flatClickable {
                                expanded = false
                                onSelect(opt)
                            }
                            .padding(horizontal = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Box(
                            Modifier.size(8.dp).clip(CircleShape)
                                .then(if (sel) Modifier.background(palette.accent) else Modifier),
                        )
                        Text(opt, color = if (sel) palette.accent else palette.fg, fontSize = 12.5.sp, fontFamily = OneByOneFonts.fontFamilyFor(opt), maxLines = 1)
                    }
                }
            }
        }
    }
}

@Composable
private fun FolderMidiSection(
    settings: PlayerSettings,
    hasStoragePermission: Boolean,
    onToggleHeadsetAutoPlay: (Boolean) -> Unit,
    onOpenStorageRoot: () -> Unit,
    onRequestStoragePermission: () -> Unit,
    onPickSoundFont: () -> Unit,
    onResetSoundFont: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    SectionLabel("Playback")
    SettingsToggleRow(
        title = "Headset & Bluetooth",
        subtitle = "Play on connect, pause on disconnect",
        checked = settings.headsetAutoPlay,
        onCheckedChange = onToggleHeadsetAutoPlay,
    )

    Spacer(Modifier.height(8.dp))
    SectionLabel("Storage")
    Text(
        "Browse all available storages (Internal Storage, SD Card, USB) directly from Storage root.",
        color = palette.fg.copy(alpha = 0.6f),
        fontSize = 12.sp,
    )
    SettingsActionRow("Open Storage Root", "Show all available storage volumes", onOpenStorageRoot)
    if (!hasStoragePermission) {
        SettingsActionRow("Grant Storage Access", "Allow full filesystem browsing across all storages", onRequestStoragePermission)
    }

    Spacer(Modifier.height(8.dp))
    SectionLabel("SoundFont (MIDI)")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
            .padding(2.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(28.dp)
                .clip(RoundedCornerShape(3.dp))
                .background(palette.accent.copy(alpha = 0.25f))
                .padding(horizontal = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                settings.soundFontName.ifBlank { "Built-in GM Synth" },
                color = palette.accent,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
    SettingsActionRow("Pick SoundFont (.sf2)", "Load any SoundFont 2 file for real MIDI instrument synthesis", onPickSoundFont)
    if (settings.soundFontUri.isNotBlank()) {
        SettingsActionRow("Use Built-in GM Synth", "Clear custom SoundFont and use the lightweight built-in synth", onResetSoundFont)
    }
}

@Composable
private fun NotificationArtworkSelectorRow(
    current: NotificationArtworkMode,
    onSelect: (NotificationArtworkMode) -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    val options = listOf(
        NotificationArtworkMode.CASSETTE to "Cassette",
        NotificationArtworkMode.ALBUM_ART to "Album art",
    )
    Row(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        options.forEach { (mode, label) ->
            val selected = mode == current
            Box(
                modifier = Modifier
                    .weight(1f)
                    .height(30.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .border(1.dp, if (selected) palette.accent else palette.subtle, RoundedCornerShape(4.dp))
                    .then(if (selected) Modifier.background(palette.accent.copy(alpha = 0.18f)) else Modifier)
                    .flatClickable { onSelect(mode) },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = label,
                    color = if (selected) palette.accent else palette.fg,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun SettingsToggleRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
            .flatClickable { onCheckedChange(!checked) }
            .padding(horizontal = 10.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(title, color = palette.fg, fontSize = 13.sp)
            Text(subtitle, color = palette.fg.copy(alpha = 0.6f), fontSize = 11.sp)
        }
        // Pill switch matching EqualizerSheet (32 x 18 dp, 14 dp circular thumb)
        Box(
            modifier = Modifier
                .size(width = 32.dp, height = 18.dp)
                .clip(CircleShape)
                .background(if (checked) palette.accent else palette.subtle)
                .flatClickable { onCheckedChange(!checked) },
        ) {
            Box(
                modifier = Modifier
                    .align(if (checked) Alignment.CenterEnd else Alignment.CenterStart)
                    .padding(horizontal = 2.dp)
                    .size(14.dp)
                    .clip(CircleShape)
                    .background(if (checked) palette.bg else palette.fg),
            )
        }
    }
}

@Composable
private fun SettingsActionRow(
    title: String,
    subtitle: String,
    onClick: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
            .flatClickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 6.dp),
    ) {
        Text(title, color = palette.fg, fontSize = 13.sp)
        Text(subtitle, color = palette.fg.copy(alpha = 0.6f), fontSize = 11.sp)
    }
}

private fun shellSwatchColor(c: CassetteShellColor): Color {
    val s = c.swatchRgb
    return Color(s[0] / 255f, s[1] / 255f, s[2] / 255f, 1f)
}


/** Small colour dot previewing a colour theme (theme background with its accent dot). */
@Composable
private fun ThemeSwatchDot(p: com.onebyone.player.ui.theme.OneByOnePalette) {
    Box(
        modifier = Modifier
            .size(14.dp)
            .clip(CircleShape)
            .background(p.bg)
            .border(1.5.dp, p.accent, CircleShape),
    )
}

/** Small colour dot for a cassette shell colour (Random = four colour quarters). */
@Composable
private fun ShellSwatchDot(opt: CassetteShellColor) {
    val palette = LocalOneByOnePalette.current
    if (opt == CassetteShellColor.Random) {
        Column(
            Modifier
                .size(14.dp)
                .clip(CircleShape)
                .border(1.dp, palette.subtle, CircleShape),
        ) {
            Row(Modifier.weight(1f).fillMaxWidth()) {
                Box(Modifier.weight(1f).fillMaxHeight().background(shellSwatchColor(CassetteShellColor.Ivory)))
                Box(Modifier.weight(1f).fillMaxHeight().background(shellSwatchColor(CassetteShellColor.Burgundy)))
            }
            Row(Modifier.weight(1f).fillMaxWidth()) {
                Box(Modifier.weight(1f).fillMaxHeight().background(shellSwatchColor(CassetteShellColor.Forest)))
                Box(Modifier.weight(1f).fillMaxHeight().background(shellSwatchColor(CassetteShellColor.Cobalt)))
            }
        }
    } else {
        Box(
            Modifier
                .size(14.dp)
                .clip(CircleShape)
                .background(shellSwatchColor(opt))
                .border(1.dp, palette.subtle, CircleShape),
        )
    }
}

/**
 * Settings -> Display: compact dropdown row. Label on the left, trigger on the right showing the
 * selected option's colour swatch + name + chevron. Tapping opens a DropdownMenu with [menuContent].
 */
@Composable
private fun ColourDropdownRow(
    label: String,
    selectedName: String,
    selectedSwatch: @Composable () -> Unit,
    menuContent: @Composable ColumnScope.(close: () -> Unit) -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    var expanded by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = label,
            color = palette.fg.copy(alpha = 0.7f),
            fontSize = 12.5.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Box {
            Row(
                modifier = Modifier
                    .widthIn(min = 124.dp, max = 176.dp)
                    .height(30.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .border(1.dp, if (expanded) palette.accent else palette.subtle, RoundedCornerShape(4.dp))
                    .flatClickable { expanded = !expanded }
                    .padding(start = 8.dp, end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                selectedSwatch()
                Text(
                    text = selectedName,
                    color = palette.fg,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                WinIcon(WinIcons.ChevronDown, palette.fg, 12.dp)
            }
            DropdownMenu(
                expanded = expanded,
                onDismissRequest = { expanded = false },
                modifier = Modifier
                    .background(palette.bg)
                    .widthIn(min = 176.dp),
            ) {
                menuContent { expanded = false }
            }
        }
    }
}

/** One option inside a colour dropdown: swatch + name, active option highlighted with a check. */
@Composable
private fun ColourDropdownItem(
    name: String,
    selected: Boolean,
    swatch: @Composable () -> Unit,
    onClick: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(30.dp)
            .padding(horizontal = 4.dp)
            .clip(RoundedCornerShape(4.dp))
            .then(if (selected) Modifier.background(palette.accent.copy(alpha = 0.18f)) else Modifier)
            .flatClickable(onClick = onClick)
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        swatch()
        Text(
            text = name,
            color = if (selected) palette.accent else palette.fg,
            fontSize = 12.5.sp,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Box(Modifier.width(14.dp), contentAlignment = Alignment.Center) {
            if (selected) Text("\u2713", color = palette.accent, fontSize = 13.sp, fontWeight = FontWeight.Bold)
        }
    }
}

/** Settings -> Display: "Cassette shell" compact dropdown (Random + 8 fixed plastic colours with swatches). */
@Composable
private fun CassetteShellSelector(currentName: String, onSelect: (String) -> Unit) {
    val current = CassetteShellColor.fromSetting(currentName)
    ColourDropdownRow(
        label = "Cassette shell",
        selectedName = current.settingName,
        selectedSwatch = { ShellSwatchDot(current) },
    ) { close ->
        CassetteShellColor.OPTIONS.forEach { opt ->
            ColourDropdownItem(
                name = opt.settingName,
                selected = opt == current,
                swatch = { ShellSwatchDot(opt) },
                onClick = {
                    close()
                    onSelect(opt.settingName)
                },
            )
        }
    }
}

/**
 * Settings -> Display: percentage stepper row, label on the left and [ - ] 100% [ + ] Reset on the
 * right (no slider). Tapping the percentage resets to 100 %.
 */
@Composable
private fun PercentStepperRow(
    label: String,
    percent: Int,
    canDecrease: Boolean,
    canIncrease: Boolean,
    onDecrease: () -> Unit,
    onIncrease: () -> Unit,
    onReset: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            text = label,
            color = palette.fg.copy(alpha = 0.7f),
            fontSize = 12.5.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        StepperButton("\u2212", enabled = canDecrease, onClick = onDecrease)
        Text(
            text = "$percent%",
            color = palette.fg.copy(alpha = 0.85f),
            fontSize = 12.5.sp,
            textAlign = TextAlign.Center,
            maxLines = 1,
            modifier = Modifier
                .width(48.dp)
                .clip(RoundedCornerShape(4.dp))
                .flatClickable(onClick = onReset)
                .padding(vertical = 4.dp),
        )
        StepperButton("+", enabled = canIncrease, onClick = onIncrease)
        Text(
            text = "Reset",
            color = palette.accent,
            fontSize = 12.sp,
            modifier = Modifier
                .clip(RoundedCornerShape(4.dp))
                .flatClickable(onClick = onReset)
                .padding(horizontal = 6.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun StepperButton(label: String, enabled: Boolean, onClick: () -> Unit) {
    val palette = LocalOneByOnePalette.current
    Box(
        modifier = Modifier
            .size(28.dp)
            .clip(RoundedCornerShape(4.dp))
            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
            .flatClickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = if (enabled) palette.fg else palette.fg.copy(alpha = 0.35f),
            fontSize = 15.sp,
            textAlign = TextAlign.Center,
        )
    }
}

/** Settings -> Integration (Android only): Exit fully closes the app, including background playback. */
@Composable
private fun IntegrationSection(onExitApp: () -> Unit) {
    val palette = LocalOneByOnePalette.current
    SectionLabel("Application")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
            .flatClickable(onClick = onExitApp)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        WinIcon(WinIcons.Close, palette.fg, 15.dp, contentDescription = "Exit")
        Column(modifier = Modifier.weight(1f)) {
            Text("Exit", color = palette.fg, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            Text(
                "Close 1by1 completely and stop background playback",
                color = palette.fg.copy(alpha = 0.6f),
                fontSize = 11.sp,
            )
        }
    }
}
