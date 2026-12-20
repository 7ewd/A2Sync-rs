# A2Sync (Rust 版) 1.0.0

<img src="assets/icon.png" width="96" align="right">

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

## 動作環境

- Windows 10 / 11 (64bit)
- A.I.VOICE2 Editor 2.15 系（2.15.1 で動作確認）
- エディタの表示言語は日本語（実行中は自動で日本語に切り替え、終了後に戻します）

## ビルド

```powershell
cargo build --release
```

`target\release\a2sync.exe` が単体で動きます（Python や DLL は不要）。

## 作者

- GitHub: [@7ewd](https://github.com/7ewd)
- X: [@_7ewd_](https://x.com/_7ewd_)

## 謝辞

- 元の [A2Sync](https://www.nicovideo.jp/watch/sm43343620)（制作：アウクシ）
- VocalShifter ライブラリ vslib（あっきー）
- 対応形式の仕様は [UtaFormatix3](https://github.com/sdercolin/utaformatix3) を参考にしました

## 注意

- A.I.VOICE2 および使用するキャラクターの利用規約を守ってください
- 作品を公開する際は、オリジナルの A2Sync 紹介動画への親作品登録・クレジットもご検討ください
