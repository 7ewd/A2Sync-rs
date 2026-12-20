# A2Sync (Rust 版) 1.0.0

<img src="assets/icon.png" width="96" align="right">

A.I.VOICE2 Editor で話すキャラクターに歌ってもらうための補助ツールです。
歌唱シーケンスファイルを読み込み、A.I.VOICE2 Editor を自動操作して
モーラごとの「話速」「高さ」を調整し、ノートのタイミングと音程に合った 1 本の WAV を書き出します。

オリジナルの [A2Sync](https://www.nicovideo.jp/watch/sm43343620)（制作：アウクシ、Python 製）が
A.I.VOICE2 Editor 2.15 系では動作しなくなったため、動作を参考に Rust で作り直したものです。
オリジナルのソースコードは含んでいません。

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

## 使い方（GUI）

1. `a2sync.exe` を起動
2. 歌唱シーケンスファイルを左の「歌唱ファイル」で選ぶ（ウィンドウへのドラッグ＆ドロップも可）。トラック番号を指定
3. 必要なら「伴奏音源（オケ）」を選ぶ（wav / mp3 / flac / ogg / m4a）。伴奏・歌声の音量と、伴奏のずれ (ms) を調整できます
4. キャラクターを選び、必要なら設定を調整 → 右上の「変換」でフレーズ分割を確認
5. 右上の「開始」で実行。A.I.VOICE2 Editor が自動で起動・操作されます（**実行中はエディタに触れないでください**）
6. 出力フォルダ（既定ではシーケンスと同じ場所の `<名前>_A2Sync`）に以下ができます
   - `<名前>.wav` … **最終的なまるごと 1 本の WAV**（伴奏を選んだ場合は伴奏と歌声をミックスしたステレオ、選ばない場合は歌声のみ）
   - `<名前>_vocal.wav` … 歌声だけ（伴奏を選んだ場合のみ）
   - `<名前>.aieprojx` … 調声済みの A.I.VOICE2 プロジェクト（エディタで続きの手直しができます）
   - `<名前>.lab` … 結合後の音素ラベル
   - `<名前>.vshp` と `<名前>_vocalshifter\` … VocalShifter プロジェクト（VocalShifter 連携をオンにした場合）

途中のプロジェクト・書き出し音声・`report.json`（フレーズごとの誤差）は **`ドキュメント\A2Sync\Temp_<名前>`** に置きます。
置き場所は「設定」（環境設定）で変えられ、使用量（MB / GB）の確認と削除もできます。

完了後のカードの「ミックスだけやり直す」で、エディタを使わずに音量やずれだけを変えて 1 本の WAV を作り直せます。

### VocalShifter 連携

サイドバーの「VocalShifter」をオンにすると、最後に VocalShifter プロジェクト（`.vshp`）を作ります。

- 各モーラの母音の頭をノート位置に合わせるタイミング制御点を入れます
- 「ピッチ補正」の強さ（0〜100%）に応じて、ピッチをノートの音高へ寄せます
- 「VocalShifter の音声を使う」をオンにすると、完成版の WAV を VocalShifter で書き出した音声にします
- `.vshp` は VocalShifter で開いて続きの手直しができます（参照する音声は `<名前>_vocalshifter\` にコピーされます）

VocalShifter ライブラリ（`vslib_x64.dll`、あっきー氏）が必要です。このリポジトリには含めていません。
元の A2Sync の `lib` フォルダなどにあれば自動で見つけます。見つからない場合は「設定」で場所を指定してください。

### 見た目

- 表示メニューまたは右上の切り替えで **ライト / ダーク / 自動（Windows の設定に合わせる）** を選べます
- アクセントカラーはピンク・ブルー・パープル・ミント・オレンジから選べます（右上の ● から）
- デザインは Apple の Human Interface Guidelines（[apple-design-skill](https://github.com/dickwu/apple-design-skill) の配色トークン）に沿っています

## 使い方（コマンドライン）

```powershell
a2sync.exe convert song.ust -v
a2sync.exe presets
a2sync.exe run song.ust --character "琴葉 茜(NV)" --out D:\out --iterations 2 --inst inst.mp3
a2sync.exe mix out\song_vocal.wav inst.mp3 out\song.wav --inst-db -4 --inst-offset-ms 0
```

`run` のオプション: `--track N` `--out DIR` `--iterations K` `--pitch-offset 半音` `--editor <aivoice.exe>`
`--no-dict`（辞書で読みを固定しない）`--no-stretch`（タイムストレッチしない）`--reopen`（完了後にエディタで開く）
`--inst 伴奏音源` `--inst-db X` `--vocal-db Y` `--inst-offset-ms Z`（伴奏とミックスして 1 本にする）
`--vocalshifter` `--vslib vslib_x64.dll` `--pitch-correction 0-100`（VocalShifter 連携）`--work 作業フォルダ`

## しくみ

1. ノートを休符でフレーズ（テキストブロック）に分け、長いノートには長音「ー」を足す。
   短い休符は無視または促音「っ」に置き換える（設定はオリジナルと同じ項目・既定値）
2. 歌詞の読みを固定するため、実行中だけユーザー辞書 (user.wdic) に各フレーズを登録してエディタを起動
3. テキストブロックの末尾に「。」を入力してエディタに解析させ、保存したプロジェクトからモーラ構造を得る
4. モーラごとの話速・高さを書き込んで一括書き出し → `.lab` の母音位置と F0（YIN）を測定 → 補正、を繰り返す
5. 最終書き出しの各フレーズを WSOLA で伸縮し、各モーラの母音開始をノート位置に揃えて 1 本にする

### 実行中に一時的に変更するもの

- ユーザー単語辞書 `Documents\AI\A.I.VOICE Editor\2.0\UserDic\WordDictionaries\user.wdic`
- エディタ設定 `%LOCALAPPDATA%\AI\A.I.VOICE Editor\2.0\app_settings.json`
  （.lab 出力・テキストブロックごとの書き出し・フォルダ選択ダイアログ・日本語表示）

どちらも実行前に `a2sync.exe` と同じフォルダの `backup\` に退避し、終了時に元へ戻します。
異常終了した場合も次回起動時に自動で復元します。
起動中のエディタに未保存の変更がある場合は、上書きしないよう処理を中止します。

## オリジナルとの違い

- タイミング補正は Rust の WSOLA で行い、VocalShifter 連携は任意にしています
- 感情パラメータはキャラクタープリセットの値をそのまま使います（モーラ単位の感情値の調整はありません）
- フレーズ一覧での個別選択・再調声には未対応です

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
