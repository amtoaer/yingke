#!/usr/bin/env bash
set -euo pipefail
# Generate two short encodes of our own test reel. Extend them by remuxing only.
d=${FIXTURES:-target/test-media}
mkdir -p "$d"
input=samples/暮色列车.mp4
ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate,sample_rate -of compact "$input"
for codec in h264 hevc; do
    if [[ "$codec" = h264 ]]; then
        filter='scale=1920:1080,setsar=1'
        encoder=h264_nvenc
    else
        filter='crop=404:720,scale=1080:1920,setsar=1'
        encoder=hevc_nvenc
    fi
    if [[ ! -s $d/$codec.mp4 ]]; then
        ffmpeg -y -nostdin -loglevel error -threads 1 -filter_threads 1 -readrate 0.9 -i "$input" -t 8 \
            -vf "$filter" -pix_fmt yuv420p -c:v "$encoder" -preset p1 -g 24 -b:v 1800k -maxrate 2M -bufsize 4M \
            -c:a copy -threads 1 "$d/$codec.mp4"
    fi
    ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate,sample_rate -of compact "$d/$codec.mp4"
    if [[ ${LONG:-1} == 1 && ! -s $d/$codec-long.mp4 ]]; then
        ffmpeg -nostdin -y -loglevel error -threads 1 -stream_loop -1 -i "$d/$codec.mp4" -t 620 -c copy "$d/$codec-long.mp4"
    fi
done
printf '#EXTM3U\n#PLAYLIST:画幅测试\nh264-long.mp4\nhevc-long.mp4\nh264-long.mp4\nhevc-long.mp4\n' >"$d/switch.m3u"
