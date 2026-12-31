package com.eduzapa.zlauncher

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.StateListDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.GridLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Lightweight Android View fallback launcher rendered only if EGL/OpenGL ES 2.0
 * initialization fails on a device. Uses a static wallpaper and D-pad focusable cards.
 */
class FallbackLauncherView(
    context: Context,
    private val scope: CoroutineScope,
    private val onLaunchApp: (String) -> Unit,
    private val onAppInfo: (String) -> Unit,
    private val onDefaultLauncher: () -> Unit,
    private val onAccessibility: () -> Unit,
    private val onSettings: () -> Unit,
) : FrameLayout(context) {
    private val wallpaperView: ImageView
    private val clockView: TextView
    private val dateView: TextView
    private val grid: GridLayout
    private var wallpaperJob: Job? = null
    private var iconJob: Job? = null
    private var currentApps: List<AppEntry> = emptyList()

    init {
        setBackgroundColor(Color.rgb(11, 14, 20))

        wallpaperView = ImageView(context).apply {
            scaleType = ImageView.ScaleType.CENTER_CROP
            alpha = 0.72f
        }
        addView(wallpaperView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        val scrim = View(context).apply {
            background = GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                intArrayOf(
                    Color.argb(195, 8, 10, 16),
                    Color.argb(135, 8, 10, 16),
                    Color.argb(220, 8, 10, 16),
                ),
            )
        }
        addView(scrim, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        val content = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(40), dp(28), dp(40), dp(20))
        }
        addView(content, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        val header = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(18))
        }
        content.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val titleCol = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
        }
        val titleView = TextView(context).apply {
            text = "Z-Launcher · Modo compatible"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 20f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        }
        val clockRow = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.BOTTOM
            setPadding(0, dp(4), 0, 0)
        }
        clockView = TextView(context).apply {
            setTextColor(Color.argb(235, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }
        dateView = TextView(context).apply {
            setTextColor(Color.argb(180, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setPadding(dp(12), 0, 0, 0)
        }
        clockRow.addView(clockView)
        clockRow.addView(dateView)
        titleCol.addView(titleView)
        titleCol.addView(clockRow)
        header.addView(titleCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))

        val buttonsRow = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
        }
        buttonsRow.addView(buildPillButton("Launcher por defecto", onDefaultLauncher))
        buttonsRow.addView(buildPillButton("Accesibilidad", onAccessibility))
        buttonsRow.addView(buildPillButton("Ajustes", onSettings))
        header.addView(buttonsRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val scroll = ScrollView(context).apply {
            isFillViewport = false
            isVerticalScrollBarEnabled = false
        }
        grid = GridLayout(context).apply {
            columnCount = GRID_COLS
            useDefaultMargins = false
        }
        scroll.addView(grid, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        loadWallpaperAsync()
    }

    fun updateClock(time: String, date: String) {
        clockView.text = time
        dateView.text = date
    }

    fun updateApps(apps: List<AppEntry>) {
        if (apps == currentApps && grid.childCount > 0) return
        currentApps = apps
        iconJob?.cancel()
        grid.removeAllViews()

        val cardMargin = dp(8)
        val iconViews = ArrayList<Pair<String, ImageView>>(apps.size)
        for ((index, app) in apps.withIndex()) {
            val card = LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER_HORIZONTAL
                isFocusable = true
                isFocusableInTouchMode = true
                isClickable = true
                isLongClickable = true
                background = buildFocusCardBackground()
                setPadding(dp(10), dp(10), dp(10), dp(10))
                setOnClickListener { onLaunchApp(app.packageName) }
                setOnLongClickListener {
                    onAppInfo(app.packageName)
                    true
                }
            }
            val icon = ImageView(context).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
            }
            val label = TextView(context).apply {
                text = app.label
                setTextColor(Color.WHITE)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                gravity = Gravity.CENTER
                setPadding(0, dp(8), 0, 0)
            }
            card.addView(icon, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(68)))
            card.addView(label, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            val params = GridLayout.LayoutParams().apply {
                width = 0
                height = ViewGroup.LayoutParams.WRAP_CONTENT
                columnSpec = GridLayout.spec(index % GRID_COLS, 1f)
                setMargins(cardMargin, cardMargin, cardMargin, cardMargin)
            }
            grid.addView(card, params)
            iconViews.add(app.packageName to icon)
        }

        if (findFocus() == null && grid.childCount > 0) {
            grid.getChildAt(0).requestFocus()
        }

        val pm = context.packageManager
        iconJob = scope.launch(Dispatchers.IO) {
            for ((pkg, imageView) in iconViews) {
                if (!isActive) return@launch
                val drawable: Drawable? = runCatching {
                    pm.getApplicationBanner(pkg) ?: pm.getApplicationIcon(pkg)
                }.getOrNull()
                if (drawable != null && isActive) {
                    withContext(Dispatchers.Main.immediate) {
                        imageView.setImageDrawable(drawable)
                    }
                }
            }
        }
    }

    fun release() {
        wallpaperJob?.cancel()
        wallpaperJob = null
        iconJob?.cancel()
        iconJob = null
    }

    private fun loadWallpaperAsync() {
        wallpaperJob?.cancel()
        val res = context.resources
        wallpaperJob = scope.launch(Dispatchers.IO) {
            val bmp = runCatching {
                val bounds = BitmapFactory.Options().apply {
                    inJustDecodeBounds = true
                    inScaled = false
                }
                BitmapFactory.decodeResource(res, R.raw.default_wallpaper, bounds)
                var sample = 1
                while ((bounds.outWidth / (sample * 2)) >= MAX_WALLPAPER_W &&
                    (bounds.outHeight / (sample * 2)) >= MAX_WALLPAPER_H
                ) {
                    sample *= 2
                }
                val opts = BitmapFactory.Options().apply {
                    inSampleSize = sample
                    inScaled = false
                    inPreferredConfig = Bitmap.Config.RGB_565
                }
                val decoded = BitmapFactory.decodeResource(res, R.raw.default_wallpaper, opts)
                    ?: return@runCatching null
                if (decoded.width > MAX_WALLPAPER_W || decoded.height > MAX_WALLPAPER_H) {
                    val scale = min(
                        MAX_WALLPAPER_W.toFloat() / decoded.width,
                        MAX_WALLPAPER_H.toFloat() / decoded.height,
                    )
                    val sw = (decoded.width * scale).roundToInt().coerceAtLeast(1)
                    val sh = (decoded.height * scale).roundToInt().coerceAtLeast(1)
                    val scaled = Bitmap.createScaledBitmap(decoded, sw, sh, true)
                    if (scaled !== decoded) decoded.recycle()
                    scaled
                } else {
                    decoded
                }
            }.getOrNull()
            if (bmp != null && isActive) {
                withContext(Dispatchers.Main.immediate) {
                    wallpaperView.setImageBitmap(bmp)
                }
            }
        }
    }

    private fun buildPillButton(label: String, onClick: () -> Unit): TextView = TextView(context).apply {
        text = label
        setTextColor(Color.WHITE)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        gravity = Gravity.CENTER
        isFocusable = true
        isFocusableInTouchMode = true
        isClickable = true
        background = buildFocusPillBackground()
        setPadding(dp(14), dp(8), dp(14), dp(8))
        setOnClickListener { onClick() }
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply {
            leftMargin = dp(8)
        }
    }

    private fun buildFocusCardBackground(): StateListDrawable = StateListDrawable().apply {
        addState(
            intArrayOf(android.R.attr.state_focused),
            GradientDrawable().apply {
                cornerRadius = dp(12).toFloat()
                setColor(Color.argb(120, 255, 255, 255))
                setStroke(dp(2), Color.WHITE)
            },
        )
        addState(
            intArrayOf(),
            GradientDrawable().apply {
                cornerRadius = dp(12).toFloat()
                setColor(Color.argb(72, 22, 26, 36))
                setStroke(dp(1), Color.argb(46, 255, 255, 255))
            },
        )
    }

    private fun buildFocusPillBackground(): StateListDrawable = StateListDrawable().apply {
        addState(
            intArrayOf(android.R.attr.state_focused),
            GradientDrawable().apply {
                cornerRadius = dp(20).toFloat()
                setColor(Color.argb(165, 255, 255, 255))
                setStroke(dp(2), Color.WHITE)
            },
        )
        addState(
            intArrayOf(),
            GradientDrawable().apply {
                cornerRadius = dp(20).toFloat()
                setColor(Color.argb(88, 28, 34, 48))
                setStroke(dp(1), Color.argb(70, 255, 255, 255))
            },
        )
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).roundToInt()

    private companion object {
        const val GRID_COLS = 5
        const val MAX_WALLPAPER_W = 1280
        const val MAX_WALLPAPER_H = 720
    }
}
