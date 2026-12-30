#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RES="$ROOT/app/src/main/res"
DOCS="$ROOT/docs"
FONT_DIR="$ROOT/app/src/main/assets/fonts"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$DOCS"

# Temporary Fontconfig pointing directly at bundled Inter fonts (zero system dependency).
cat > "$TMP/fonts.conf" <<EOF
<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <dir>$FONT_DIR</dir>
  <cachedir>$TMP/fc-cache</cachedir>
</fontconfig>
EOF
export FONTCONFIG_FILE="$TMP/fonts.conf"

echo "Bundled fonts detected by fontconfig:"
fc-list : family style file

# 1. Adaptive icon background (108x108 virtual canvas, full bleed).
cat > "$TMP/icon_bg.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108" width="108" height="108">
  <defs>
    <linearGradient id="bgBase" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#182132"/>
      <stop offset="52%" stop-color="#0D121B"/>
      <stop offset="100%" stop-color="#080B10"/>
    </linearGradient>
    <radialGradient id="alpineGlow" cx="22%" cy="16%" r="68%">
      <stop offset="0%" stop-color="#648BC8" stop-opacity="0.24"/>
      <stop offset="48%" stop-color="#3E6199" stop-opacity="0.09"/>
      <stop offset="100%" stop-color="#0D121B" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="glassSheen" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.09"/>
      <stop offset="100%" stop-color="#FFFFFF" stop-opacity="0"/>
    </linearGradient>
    <radialGradient id="vignette" cx="50%" cy="55%" r="65%">
      <stop offset="55%" stop-color="#000000" stop-opacity="0"/>
      <stop offset="100%" stop-color="#000000" stop-opacity="0.32"/>
    </radialGradient>
  </defs>
  <rect width="108" height="108" fill="url(#bgBase)"/>
  <rect width="108" height="108" fill="url(#alpineGlow)"/>
  <ellipse cx="54" cy="6" rx="68" ry="38" fill="url(#glassSheen)"/>
  <rect width="108" height="108" fill="url(#vignette)"/>
</svg>
EOF

# 2. Adaptive icon foreground (108x108 transparent canvas, architectural Z inside 66dp safe zone).
cat > "$TMP/icon_fg.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108" width="108" height="108">
  <defs>
    <linearGradient id="zGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF"/>
      <stop offset="58%" stop-color="#EEF3FA"/>
      <stop offset="100%" stop-color="#D4DFEE"/>
    </linearGradient>
    <linearGradient id="topEdge" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.9"/>
      <stop offset="50%" stop-color="#FFFFFF" stop-opacity="0.55"/>
      <stop offset="100%" stop-color="#FFFFFF" stop-opacity="0.15"/>
    </linearGradient>
    <filter id="softShadow" x="-30%" y="-30%" width="160%" height="160%">
      <feDropShadow dx="0" dy="2.2" stdDeviation="2.6" flood-color="#02050A" flood-opacity="0.55"/>
    </filter>
  </defs>
  <!-- Crisp architectural Z spanning 36..72 (optical diagonal thickness ~6.14 matching 6.0 bars) -->
  <g filter="url(#softShadow)">
    <path d="M 36 36 H 72 V 42 L 45.2 66 H 72 V 72 H 36 V 66 L 62.8 42 H 36 Z"
          fill="url(#zGrad)" stroke="url(#zGrad)" stroke-width="1.3" stroke-linejoin="round"/>
    <line x1="37" y1="36.2" x2="71" y2="36.2" stroke="url(#topEdge)" stroke-width="0.6" stroke-linecap="round"/>
  </g>
</svg>
EOF

# 3. Preview composite icon (512x512 rounded squircle).
cat > "$TMP/icon_preview.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108" width="512" height="512">
  <defs>
    <clipPath id="squircle">
      <rect x="4" y="4" width="100" height="100" rx="23" ry="23"/>
    </clipPath>
    <linearGradient id="bgBase" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#182132"/>
      <stop offset="52%" stop-color="#0D121B"/>
      <stop offset="100%" stop-color="#080B10"/>
    </linearGradient>
    <radialGradient id="alpineGlow" cx="22%" cy="16%" r="68%">
      <stop offset="0%" stop-color="#648BC8" stop-opacity="0.24"/>
      <stop offset="48%" stop-color="#3E6199" stop-opacity="0.09"/>
      <stop offset="100%" stop-color="#0D121B" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="glassSheen" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.09"/>
      <stop offset="100%" stop-color="#FFFFFF" stop-opacity="0"/>
    </linearGradient>
    <linearGradient id="rimGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.30"/>
      <stop offset="100%" stop-color="#FFFFFF" stop-opacity="0.06"/>
    </linearGradient>
    <linearGradient id="zGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF"/>
      <stop offset="58%" stop-color="#EEF3FA"/>
      <stop offset="100%" stop-color="#D4DFEE"/>
    </linearGradient>
    <filter id="softShadow" x="-30%" y="-30%" width="160%" height="160%">
      <feDropShadow dx="0" dy="2.2" stdDeviation="2.6" flood-color="#02050A" flood-opacity="0.55"/>
    </filter>
  </defs>
  <g clip-path="url(#squircle)">
    <rect x="4" y="4" width="100" height="100" fill="url(#bgBase)"/>
    <rect x="4" y="4" width="100" height="100" fill="url(#alpineGlow)"/>
    <ellipse cx="54" cy="8" rx="64" ry="34" fill="url(#glassSheen)"/>
    <g filter="url(#softShadow)">
      <path d="M 36 36 H 72 V 42 L 45.2 66 H 72 V 72 H 36 V 66 L 62.8 42 H 36 Z"
            fill="url(#zGrad)" stroke="url(#zGrad)" stroke-width="1.3" stroke-linejoin="round"/>
    </g>
    <rect x="4.5" y="4.5" width="99" height="99" rx="22.5" ry="22.5" fill="none" stroke="url(#rimGrad)" stroke-width="0.9"/>
  </g>
</svg>
EOF

# 4. Android TV Banner (640x360 virtual canvas -> 640x360 xhdpi & 1280x720 xxxhdpi).
cat > "$TMP/banner.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="640" height="360">
  <defs>
    <linearGradient id="bgBase" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#182132"/>
      <stop offset="52%" stop-color="#0D121B"/>
      <stop offset="100%" stop-color="#080B10"/>
    </linearGradient>
    <radialGradient id="alpineGlow" cx="24%" cy="22%" r="65%">
      <stop offset="0%" stop-color="#648BC8" stop-opacity="0.22"/>
      <stop offset="50%" stop-color="#3E6199" stop-opacity="0.08"/>
      <stop offset="100%" stop-color="#0D121B" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="rightWarmth" cx="82%" cy="84%" r="55%">
      <stop offset="0%" stop-color="#3D5680" stop-opacity="0.14"/>
      <stop offset="100%" stop-color="#080B10" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="badgeFill" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.12"/>
      <stop offset="100%" stop-color="#FFFFFF" stop-opacity="0.04"/>
    </linearGradient>
    <linearGradient id="badgeRim" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.42"/>
      <stop offset="55%" stop-color="#FFFFFF" stop-opacity="0.16"/>
      <stop offset="100%" stop-color="#FFFFFF" stop-opacity="0.09"/>
    </linearGradient>
    <linearGradient id="zGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#FFFFFF"/>
      <stop offset="100%" stop-color="#D4DFEE"/>
    </linearGradient>
    <linearGradient id="wordGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#F7F9FC"/>
      <stop offset="100%" stop-color="#D6E0EE"/>
    </linearGradient>
    <filter id="badgeShadow" x="-25%" y="-25%" width="150%" height="160%">
      <feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#020408" flood-opacity="0.58"/>
    </filter>
    <filter id="zShadow" x="-30%" y="-30%" width="160%" height="160%">
      <feDropShadow dx="0" dy="2" stdDeviation="2.5" flood-color="#020408" flood-opacity="0.5"/>
    </filter>
  </defs>

  <rect width="640" height="360" fill="url(#bgBase)"/>
  <rect width="640" height="360" fill="url(#alpineGlow)"/>
  <rect width="640" height="360" fill="url(#rightWarmth)"/>

  <!-- Centered lockup: 104 badge + 30 gap + ~256 wordmark = ~390px -> x=125 -->
  <g filter="url(#badgeShadow)">
    <rect x="125" y="128" width="104" height="104" rx="26" ry="26"
          fill="url(#badgeFill)" stroke="url(#badgeRim)" stroke-width="1.2"/>
  </g>
  <g transform="translate(177, 180) scale(1.40) translate(-54, -54)" filter="url(#zShadow)">
    <path d="M 36 36 H 72 V 42 L 45.2 66 H 72 V 72 H 36 V 66 L 62.8 42 H 36 Z"
          fill="url(#zGrad)" stroke="url(#zGrad)" stroke-width="1.3" stroke-linejoin="round"/>
  </g>

  <text x="260" y="197"
        font-family="Inter"
        font-weight="600"
        font-size="48"
        letter-spacing="-1.0"
        fill="url(#wordGrad)">Z-Launcher</text>
</svg>
EOF

# Render adaptive icon mipmaps.
for pair in "mdpi:108" "hdpi:162" "xhdpi:216" "xxhdpi:324" "xxxhdpi:432"; do
  density="${pair%%:*}"
  size="${pair##*:}"
  dir="$RES/mipmap-$density"
  mkdir -p "$dir"
  rsvg-convert -w "$size" -h "$size" "$TMP/icon_bg.svg" -o "$dir/ic_launcher_background.png"
  rsvg-convert -w "$size" -h "$size" "$TMP/icon_fg.svg" -o "$dir/ic_launcher_foreground.png"
done

# Render Android TV banners.
mkdir -p "$RES/drawable-xhdpi" "$RES/drawable-xxxhdpi"
rsvg-convert -w 640 -h 360 "$TMP/banner.svg" -o "$RES/drawable-xhdpi/banner.png"
rsvg-convert -w 1280 -h 720 "$TMP/banner.svg" -o "$RES/drawable-xxxhdpi/banner.png"

# Render preview composite icon.
rsvg-convert -w 512 -h 512 "$TMP/icon_preview.svg" -o "$DOCS/brand-icon-preview.png"

echo "Generated brand assets:"
file "$RES"/mipmap-*/ic_launcher_*.png "$RES"/drawable-*/banner.png "$DOCS/brand-icon-preview.png"
