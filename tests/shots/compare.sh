#!/bin/sh
# Build one review image without changing the source shots.
set -eu

usage() {
  echo 'Usage: tests/shots/compare.sh OUTPUT.png SCENE.png SCENE.png [...]'
  echo 'Rows contain two scenes in argument order. Each label is the source filename.'
}

fail() {
  printf 'compare.sh: %s\n' "$1" >&2
  exit 1
}

if [ "$#" -eq 1 ] && [ "$1" = --help ]; then
  usage
  exit 0
fi
[ "$#" -ge 3 ] || { usage >&2; exit 2; }
case $1 in
  /*.png) out=$1 ;;
  *.png) out=$PWD/$1 ;;
  *) fail 'output name must end in .png' ;;
esac
shift
[ ! -e "$out" ] || fail "output already exists: $out"
for tool in ffmpeg ffprobe; do
  command -v "$tool" >/dev/null || fail "$tool is required (install FFmpeg)"
done
ffmpeg -hide_banner -filters 2>/dev/null | grep -q ' drawtext ' ||
  fail 'FFmpeg must provide the drawtext filter'

width=0 height=0
for file do
  case $file in
    /*) ;;
    *) file=$PWD/$file ;;
  esac
  [ -f "$file" ] && [ -r "$file" ] || fail "cannot read input: $file"
  dims=$(ffprobe -v error -select_streams v:0 -show_entries stream=codec_name,width,height \
    -of csv=p=0 "$file") || fail "cannot read PNG dimensions: $file"
  case $dims in
    png,*,*) dims=${dims#png,} ;;
    *) fail "input is not a PNG: $file" ;;
  esac
  w=${dims%,*} h=${dims#*,}
  name=${file##*/}
  # Reserve room for the label, including on small input images.
  label_width=$((24 * ${#name} + 24))
  [ "$label_width" -le "$width" ] || width=$label_width
  [ "$w" -le "$width" ] || width=$w
  [ "$h" -le "$height" ] || height=$h
done
height=$((height + 36))

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
graph= streams= layout=
i=0
for file do
  case $file in
    /*) ;;
    *) file=$PWD/$file ;;
  esac
  printf '%s' "${file##*/}" > "$tmp/label$i"
  graph="$graph[$i:v]format=rgba,pad=$width:$height:0:36:color=0x20242b,drawtext=textfile=label$i:expansion=none:fontcolor=white:fontsize=21:x=12:y=7[s$i];"
  streams="$streams[s$i]"
  layout="$layout${layout:+|}$((i % 2 * width))_$((i / 2 * height))"
  shift
  set -- "$@" -f image2 -pattern_type none -i "$file"
  i=$((i + 1))
done

(cd "$tmp" && ffmpeg -hide_banner -loglevel error -n "$@" \
  -filter_complex_threads 1 \
  -filter_complex "$graph${streams}xstack=inputs=$i:layout=$layout:fill=0x20242b" \
  -frames:v 1 -f image2 -update 1 "$out") || fail "could not write comparison: $out"
