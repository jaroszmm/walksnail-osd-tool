# Walksnail OSD overlay and hide tool

**Karen Edition**

[![Latest release](https://img.shields.io/github/v/release/jaroszmm/walksnail-osd-tool?label=latest%20release)](https://github.com/jaroszmm/walksnail-osd-tool/releases/latest)

Puts the flight controller OSD and SRT data on your Walksnail Avatar goggle or VRX recording, and hides what you do not want to share.

You posted a lovely sunset flight. Within minutes, Karen had paused it, zoomed in, noted your coordinates, calculated your altitude and drafted a strongly worded letter to the aviation authority, the mayor and her cousin who "knows drones".

Not today, Karen. After a **TITANic** effort, one switch now hides your GPS position, altitude and home distance, or replaces them with a message of your choice.

## What it does

- **Privacy:** automatic hiding of GPS coordinates (including PLUS CODE on ArduPilot), altitude and home distance, on the flight and stats screens. FAA mode does it in one click.
- **Your own text** in place of the hidden values.
- **Ranges:** different hiding, or no OSD at all, for different parts of a video.
- **Preview:** your real video behind the OSD, with jumps to an exact time or frame.
- **Saving frames:** with the video, or the OSD alone on a transparent background.
- **Rendering:** option to match the settings of the source video.
- **Looks and setup:** dark theme, new layout and a portable version.

It also keeps what the original does well: hardware-accelerated encoding, H.264 and H.265, positioning and masking of the OSD, SRT data, chroma key output and 1440p upscaling.

**Tested on:** ArduPilot, INAV 7 and INAV 9. Betaflight support is included but not tested in this edition.

## Download (Windows)

Get it from the [latest release](https://github.com/jaroszmm/walksnail-osd-tool/releases/latest):

- **Portable:** unzip `walksnail-osd-tool-windows-portable.zip` and run `bin\\walksnail-osd-tool.exe`. Keep the `bin` and `ffmpeg` folders together.
- **Installer:** unzip `walksnail-osd-tool-windows.zip` and run the installer.

## How to use

1. **Open files** (or drop them on the window): the `.mp4` recording and an OSD font `.png`. The `.osd` and `.srt` files with the same name load with the video.
2. Check the firmware shown in the **Whole video** panel.
3. Turn on **FAA mode**, or choose what to hide one by one. Type your **Replacement text**, and turn on **Text instead of GPS** to show it where the latitude was.
4. Drag the **Position** slider, or type a time or frame number and press Enter, to check the result.
5. For parts that need other settings, use **Add range** under the timeline.
6. **Start render.**

**Save frame as image** saves what the preview shows. With **Show video** off, the background is transparent.

## Privacy

Only OSD data is hidden. Landmarks in the picture can still give you away, and your original video and `.osd` files stay unchanged. Watch your video before posting.

## Credits

Based on [walksnail-osd-tool](https://github.com/avsaase/walksnail-osd-tool) by **Alexander van Saase (avsaase)**, who did the original work. Huge kudos! Licensed under the [GNU GPL v3](https://github.com/jaroszmm/walksnail-osd-tool/blob/master/LICENSE.md). This is a modified version, changed in December 2026.

## Vibe coding notice

The changes in this edition are pure vibe programming: coded entirely by Claude, Anthropic's AI. I came up with the ideas and did the testing.

**Updates will come whenever I am ready.**

## Disclaimer

This project is not affiliated with Walksnail/Caddx, ArduPilot, INAV or Betaflight. Follow the rules that apply where you fly.
