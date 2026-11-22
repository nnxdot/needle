#!/usr/bin/env bash
# Makes the test music videos for Needle's iPhone/iPad video tests, LIKE a real source's files
# (no real video is ever fetched): picture only, H.264 High with B-frames, fragmented MP4 with a
# `sidx` index and an edit list; and each video's sound as its own file (silent AAC, also
# fragmented MP4). The picture shows its own time in large digits, its frame number, and a white
# band that flashes for 0.1 s at each whole second, so a picture proves the timing.
#   make-video-files.sh <ffmpeg> <bold font file> <out folder>
# The files are not in the repository (media/ is ignored). ffmpeg with libx264 is a local tool
# only.
set -euo pipefail
ffmpeg="$1"
font="$2"
out="$3"
mkdir -p "$out"

picture() { # name width height seconds colour label
    local name="$1" w="$2" h="$3" secs="$4" colour="$5" label="$6"
    local big=$((h / 3)) small=$((h / 18))
    local vf="drawtext=fontfile='${font}':text='%{eif\:t\:d}.%{eif\:mod(t*10\,10)\:d}':fontsize=${big}:fontcolor=white:x=(w-tw)/2:y=(h-th)/2"
    vf+=",drawtext=fontfile='${font}':text='${label}  frame %{n}':fontsize=${small}:fontcolor=white:x=${small}:y=${small}"
    vf+=",drawbox=x=0:y=ih-${small}*2:w=iw:h=${small}*2:color=white:t=fill:enable='lt(mod(t\,1)\,0.1)'"
    "$ffmpeg" -hide_banner -loglevel error -y -f lavfi -i "color=c=${colour}:s=${w}x${h}:r=30:d=${secs}" -vf "$vf" \
        -c:v libx264 -profile:v high -preset veryfast -bf 3 -g 60 -keyint_min 60 -sc_threshold 0 \
        -b:v "$7" -maxrate "$7" -bufsize "$8" -pix_fmt yuv420p -an \
        -use_editlist 1 -movflags +frag_keyframe+empty_moov+delay_moov+global_sidx+default_base_moof "$out/$name.mp4"
}

sound() { # name seconds
    "$ffmpeg" -hide_banner -loglevel error -y -f lavfi -i "anullsrc=r=44100:cl=stereo" -t "$2" -c:a aac -b:a 128k \
        -frag_duration 2000000 -movflags +frag_keyframe+empty_moov+default_base_moof "$out/$1.mp4"
}

# Harbour Lantern's video: the same length as its song (60 s), 1080 lines.
picture v60-1080 1920 1080 60 0x1d3557 "60 s video 1080" 4M 8M
# Tidewater's video: 8 s longer than its song (68 s), 720 lines.
picture v68-720 1280 720 68 0x5a189a "68 s video 720" 2M 4M
sound a60 60
sound a68 68

# Each video's wide still (what a source gives as its thumbnail): the video's colour, "STILL"
# and its name, so a picture tells the still from a live frame.
still() { # id colour label
    "$ffmpeg" -hide_banner -loglevel error -y -f lavfi -i "color=c=$2:s=1280x720:d=1" -frames:v 1 \
        -vf "drawtext=fontfile='${font}':text='STILL':fontsize=200:fontcolor=white@0.85:x=(w-tw)/2:y=(h-th)/2,drawtext=fontfile='${font}':text='$3':fontsize=44:fontcolor=white:x=40:y=40" \
        "$out/still-$1.jpg"
}
still hv1 0x1d3557 "Harbour Lantern video"
still hv2 0x5a189a "Tidewater video"
still hv3 0x5a189a "Fog Bell video"
still hvr1 0x1d3557 "Refused once"
still hvr2 0x1d3557 "Refused"
