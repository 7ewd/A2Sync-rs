# A2Sync (Rust 版) 1.0.0

<img src="assets/icon.png" width="70" align="right">

バイブコーディング✅

## 対応ファイル

[UtaFormatix3](https://github.com/sdercolin/utaformatix3) が読み込める形式のうち、DV と TSSLN 以外に対応しています。

| ソフト | 拡張子 |
|---|---|
| UTAU / OpenUtau | `.ust` `.ustx` |
| VOCALOID 2 / 3・4 / 5・6 | `.vsq` `.vsqx` `.vpr` |
| Synthesizer V | `.svp` `.s5p` |
| CeVIO | `.ccs` |
| Piapro Studio NT | `.ppsf` |
| MusicXML | `.musicxml` `.xml` `.mxl` |
| MIDI（標準 / VOCALOID 形式） | `.mid` |
| UtaFormatix | `.ufdata` |

## ビルド

```powershell
cargo build --release
```

`target\release\a2sync.exe` が単体で動きます（Python や DLL は不要）。

## 作者

- GitHub: [@7ewd](https://github.com/7ewd)
- X: [@_7ewd_](https://x.com/_7ewd_)

## 謝辞

- [A2Sync](https://www.nicovideo.jp/watch/sm43343620)
- [VocalShifter](https://ackiesound.ifdef.jp/)
- [UtaFormatix3](https://github.com/sdercolin/utaformatix3)
