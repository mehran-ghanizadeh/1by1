package com.onebyone.player.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.onebyone.player.R
import com.onebyone.player.ui.theme.LocalOneByOnePalette

/** Icons ported verbatim from 1by1Rust/assets/icons (vector drawables ic_w_*). */
object WinIcons {
    val Play = R.drawable.ic_w_play
    val Pause = R.drawable.ic_w_pause
    val Stop = R.drawable.ic_w_stop
    val Prev = R.drawable.ic_w_prev
    val Next = R.drawable.ic_w_next
    val RepeatAll = R.drawable.ic_w_repeat_all
    val RepeatOne = R.drawable.ic_w_repeat_one
    val Shuffle = R.drawable.ic_w_shuffle
    val Eq = R.drawable.ic_w_eq
    val Settings = R.drawable.ic_w_settings
    val Folder = R.drawable.ic_w_folder
    val Drive = R.drawable.ic_w_drive
    val Audio = R.drawable.ic_w_audio
    val Up = R.drawable.ic_w_up
    val Back = R.drawable.ic_w_back
    val Volume = R.drawable.ic_w_volume
    val VolumeMute = R.drawable.ic_w_volume_mute
    val Reset = R.drawable.ic_w_reset
    val Close = R.drawable.ic_w_win_close
    val ChevronDown = R.drawable.ic_w_chevron_down
    val ChevronLeft = R.drawable.ic_w_chevron_left
    val Sun = R.drawable.ic_w_sun
    val Moon = R.drawable.ic_w_moon
    val Font = R.drawable.ic_w_font
    val Integration = R.drawable.ic_w_integration
    val Application = R.drawable.ic_w_application
    val ScreenRotation = R.drawable.ic_w_screen_rotation
    val OrientationLock = R.drawable.ic_w_orientation_lock
}

@Composable
fun WinIcon(
    icon: Int,
    tint: Color,
    size: Dp,
    modifier: Modifier = Modifier,
    contentDescription: String? = null,
) {
    Icon(
        painter = painterResource(id = icon),
        contentDescription = contentDescription,
        tint = tint,
        modifier = modifier.size(size),
    )
}

/** Clickable without the Material ripple, matching the flat GPUI hover look. */
@Composable
fun Modifier.flatClickable(enabled: Boolean = true, onClick: () -> Unit): Modifier {
    val source = remember { MutableInteractionSource() }
    return this.clickable(interactionSource = source, indication = null, enabled = enabled, onClick = onClick)
}

/**
 * Square icon button like 1by1Rust transport_button: side x side, 4 dp radius, no fill,
 * hover fill only exists on desktop.
 */
@Composable
fun WinIconButton(
    icon: Int,
    contentDescription: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    side: Dp = 32.dp,
    iconSize: Dp = 16.dp,
    tint: Color? = null,
    iconAlpha: Float = 1f,
    underline: Boolean = false,
) {
    val palette = LocalOneByOnePalette.current
    Box(
        modifier = modifier
            .size(side)
            .clip(RoundedCornerShape(4.dp))
            .flatClickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        WinIcon(icon, (tint ?: palette.fg).copy(alpha = iconAlpha), iconSize, contentDescription = contentDescription)
        if (underline) {
            // toggle_glyph underline: 0.625 rem wide, 0.09375 rem tall, accent 80 %, just under the glyph
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .offset(y = (-2).dp)
                    .size(width = 10.dp, height = 1.5.dp)
                    .clip(RoundedCornerShape(1.dp))
                    .background(palette.accent.copy(alpha = 0.8f)),
            )
        }
    }
}

/** Small crisp close / reset button (dialog_close_button): 1.5 rem square, glyph at 80 % opacity. */
@Composable
fun WinSmallIconButton(
    icon: Int,
    contentDescription: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    iconSize: Dp = 11.dp,
) {
    val palette = LocalOneByOnePalette.current
    Box(
        modifier = modifier
            .size(28.dp)
            .clip(RoundedCornerShape(4.dp))
            .flatClickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        WinIcon(icon, palette.fg.copy(alpha = 0.8f), iconSize, contentDescription = contentDescription)
    }
}

/** Layered drop shadow approximating 1by1Rust floating_shadow(). */
fun Modifier.floatingShadow(radius: Dp = 8.dp): Modifier =
    this.shadow(
        elevation = 16.dp,
        shape = RoundedCornerShape(radius),
        clip = false,
        ambientColor = Color.Black.copy(alpha = 0.6f),
        spotColor = Color.Black.copy(alpha = 0.75f),
    )

/**
 * Full-screen overlay container. [scrim] null = transparent click-catcher (EQ panel),
 * otherwise a dim colour (dialogs use #00000066 like 1by1Rust).
 */
@Composable
fun WinOverlay(
    onOutsideClick: () -> Unit,
    scrim: Color?,
    contentAlignment: Alignment,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .then(if (scrim != null) Modifier.background(scrim) else Modifier)
            .flatClickable(onClick = onOutsideClick),
        contentAlignment = contentAlignment,
        content = content,
    )
}

/** Flat bordered text button (prompt Cancel / OK, details Close). */
@Composable
fun WinTextButton(
    label: String,
    primary: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val palette = LocalOneByOnePalette.current
    val borderColor = if (primary) palette.accent else palette.subtle
    val textColor = if (primary) palette.accent else palette.fg
    Box(
        modifier = modifier
            .height(28.dp)
            .clip(RoundedCornerShape(4.dp))
            .border(1.dp, borderColor.copy(alpha = if (enabled) 1f else 0.5f), RoundedCornerShape(4.dp))
            .flatClickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        com.onebyone.player.ui.theme.Text(
            text = label,
            color = textColor.copy(alpha = if (enabled) 1f else 0.5f),
            fontSize = 13.sp,
            maxLines = 1,
        )
    }
}
