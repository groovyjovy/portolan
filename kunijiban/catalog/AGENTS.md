# AGENTS.md — KuniJiban ボーリング柱状図

AIエージェント向けの利用ガイド。人間向けの説明は README.md を参照。

## 概要

国土地盤情報検索サイト「KuniJiban」（国土交通省・土木研究所・港湾空港技術研究所）が公開している
ボーリング柱状図（BED XML、Ver 1.10〜4.00、約20.3万本）を、クエリしやすい8つの表に分けたもの。
元の XML は1本1ファイル・Shift_JIS・バージョンごとに要素名やコード表が違うため、そのままでは扱いにくい。

| コレクション | 形式 | 1行の単位 | 行数 |
|---|---|---|---|
| `boreholes/` | GeoParquet（Point） | ボーリング1本（位置・調査の情報） | 約20.3万 |
| `layers/` | Parquet | 地層区分1層 | 約164万 |
| `spt/` | Parquet | 標準貫入試験1回（N値） | 約285万 |
| `water_levels/` | Parquet | 孔内水位の測定1回 | 約46万 |
| `colors/` | Parquet | 色調の区間 | 約171万 |
| `descriptions/` | Parquet | 観察記事の区間 | 約127万 |
| `density_consistency/` | Parquet | 相対密度・相対稠度の区間 | 約46万 |
| `samples/` | Parquet | 採取した試料1つ | 約50万 |

**8つの表は `borehole_id` で結合する。** 位置を持つのは `boreholes` だけなので、
場所で絞り込むときは必ず `boreholes` で先に絞ってから他の表を結合すること。

## アクセス方法

ベースURL: `${BASE_URL}`

```sql
-- DuckDB
INSTALL spatial; LOAD spatial;
SET VARIABLE base = '${BASE_URL}';

-- 羽田空港の周辺にあるボーリングと、その N値
WITH bh AS (
  SELECT borehole_id, borehole_name, ground_level_m, geometry
  FROM read_parquet(getvariable('base') || '/boreholes/boreholes.parquet')
  WHERE geometry_bbox.xmin BETWEEN 139.76 AND 139.80
    AND geometry_bbox.ymin BETWEEN 35.53 AND 35.57
)
SELECT bh.borehole_id, bh.borehole_name, s.depth_m, s.blow_count, s.n_value_converted
FROM bh
JOIN read_parquet(getvariable('base') || '/spt/spt.parquet') s USING (borehole_id)
ORDER BY bh.borehole_id, s.depth_m;
```

- `geometry_bbox` 列で範囲を絞ると、ファイルの必要な部分だけを HTTP Range で読む。全件を読み込まないこと
- `boreholes` 以外の表は `borehole_id` → 深度の順に並んでいる
- 深さの区間（`depth_top_m` / `depth_bottom_m`）は表ごとに別々に記録されている（地層・色調・観察記事・相対密度稠度の区切りは一致しない）。
  表どうしを深さで結合するときは `a.depth_top_m < b.depth_bottom_m AND a.depth_bottom_m > b.depth_top_m` のように区間の重なりで判定する

## 座標と標高（重要）

- `boreholes.geometry` と `lon` / `lat` は **JGD2011（EPSG:6668）として宣言**している。WGS84 とは実用上同じとみてよい
- 旧日本測地系で記録された点（`source_datum = 'tokyo'`、約6,000本）は TKY2JGD で JGD2000 に変換済み（平均で約435m移動）
- **地震による地殻変動の補正（PatchJGD）はかけていない。** JGD2000 で記録された点（約15万本）は記録値のまま。
  東北地方太平洋沖地震などの影響域では、JGD2011 の正しい位置から数m程度ずれることがある
- 元の座標と測地系は `source_lon` / `source_lat` / `source_datum` に残してある
- 測地系が不明な点（`source_datum = 'unknown'`、約100本）は記録値をそのまま使っている
- `ground_level_m`（孔口標高）は、仕様（地質・土質調査成果電子納品要領の付属資料5）では東京湾平均海面（T.P.）基準と決まっている。
  ただし KuniJiban の「利用上の留意点」によると、河川や港湾の工事などでは、その地域に適した基準面が使われていることがある。
  Ver 4.00 で別の要素（ローカル座標）に A.P.（荒川工事基準面）の値も書いている797本では、779本（98%）で A.P. の値と孔口標高の差が約1.13m（A.P. と T.P. の差）で、孔口標高は T.P. だった。
  差が0（A.P. のまま書いたとみられる）や符号が逆のものも数本ある。Ver 2.10 以前はこの方法では確かめられない
- 桁がおかしい孔口標高も残っている（例: 8339 m、-200.48 m）。標高で集計するときは外れ値に注意する
- 深度（`depth_*`）はすべて孔口（地表）からの深さ（m）。標高に直すには `ground_level_m - depth` とする
- DuckDB の距離関数（`ST_Distance_Sphere` など）は、既定では座標を［緯度, 経度］の順として扱う。このカタログの geometry は［経度, 緯度］なので、
  **先に `SET geometry_always_xy = true;` を実行すること**（しないと東西方向の距離が2割ほど長く出るなど、距離が狂う）

## データ品質の注意

- 値は調査時点のもの。孔内水位も掘削したときの測定で、その後の沈下・圧密・土地改変は反映されない
- KuniJiban は、位置・書式・柱状図を表示できるかなどの品質は確認しているが、原本との照合はしていない。原本が誤っていれば、位置や値も誤っている
- 電子納品より前の土質試験や原位置試験の値には、SI 単位に直していないものがある。このカタログはそれらの試験の結果を含まないが、元の XML を読むときは注意する
- 以上の3つは KuniJiban の「利用上の留意点」（https://www.kunijiban.pwri.go.jp/jp/attention.html）による
- 土質名（`layers.soil_name`）は自由記述で、約1.9万種の表記揺れがある。**版をまたいで使える統一の土質キーはない。**
  `layers.soil_code`（9桁の岩石・土コード）は Ver 3.00 / 4.00 の XML に書かれたものだけで、Ver 2.xx には別体系の5桁の分類コードが `layers.soil_code_legacy` にあり、
  Ver 1.10 にはどちらもない。土質名からコードを推定することはしていない（詳しくは `layers/AGENTS.md`）
- 柱状図記号（`layers.symbol`）は仕様上自由に付けてよいため、統一キーとして使ってはいけない
- N値は50回で打ち切ることが多い（全体の約3割）。地盤の固さを比べるときは `n_value_converted` を使い、極端な値は上限を設けて丸める
- XML を解釈できなかった52本（要素の重複・欠落でパーサが読めないもの40本、経度緯度が読めないもの12本）は含まれない。
  孔口標高が空か数として読めない（「不明」「H=66.64」など）ボーリング753本は含めていて、`ground_level_m` が NULL

## 分布の偏り・二重登録・同じ座標（集計の前に読むこと）

このカタログは、KuniJiban のレコードを消したり統合したりせず、そのまま載せている。数えたり分布を見たりする前に、次の点を確かめること。

- **分布の偏り**：KuniJiban は主に国（地方整備局・開発局など）の道路・河川・砂防・港湾の工事のボーリング。
  都市部の民間の建物や自治体の工事のボーリングはほとんど入っておらず、点は道路や川に沿って並ぶ。
  ボーリングがない場所は「地盤の情報がない」のではなく、「このデータに入っていない」だけ
- **同じボーリングの二重登録**：座標も、地層の深さと土質名の並びもまったく同じで、ID だけが違うボーリングが約7,000組ある
  （余分は約7,400本、全体の約4%。BED の版だけが違うものが多い。1組に最大12本）。
  `kunijiban_code` の頭（`B4KJ2018…` と `B4KJ2022…` など）が違う組が多く、KuniJiban の取り込みが重なったものとみられる
- **座標だけが同じ別々のボーリング**：名前・深さ・地層の違うボーリングが同じ座標にあるところが約6,000地点・約1.6万本ある（1点に最大32本）。
  調査地の代表点の座標をすべてのボーリングに付けたとみられ、こうした点の位置の精度は低い
- **仕様書の記入例**：事業名・調査名・発注機関などに「○○」が入った、BED 仕様書の記入例とみられるボーリングが9本ある（`survey_name LIKE '%○○%'`）

見分けるクエリ（DuckDB）：

```sql
-- dup_n：同じ座標・同じ地層の並びのボーリングの数（2以上なら二重登録とみられる）
-- at_same_point：同じ座標にあるボーリングの数（dup_n より大きければ、座標を共有する別のボーリングがある）
WITH sig AS (
  SELECT borehole_id, string_agg(depth_bottom_m || ':' || coalesce(soil_name, ''), '|' ORDER BY layer_no) AS layer_sig
  FROM read_parquet('${BASE_URL}/layers/layers.parquet') GROUP BY 1
), flagged AS (
  SELECT b.borehole_id, b.bed_version, b.survey_name,
         count(*) OVER (PARTITION BY round(b.lon, 6), round(b.lat, 6), s.layer_sig) AS dup_n,
         count(*) OVER (PARTITION BY round(b.lon, 6), round(b.lat, 6)) AS at_same_point
  FROM read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b JOIN sig s USING (borehole_id)
)
SELECT * FROM flagged WHERE dup_n > 1 OR at_same_point > 1 ORDER BY at_same_point DESC, dup_n DESC LIMIT 20;
-- 二重登録を1本として数えるなら count(DISTINCT (round(lon, 6), round(lat, 6), layer_sig)) のようにする
```

## 含まれないもの

BED XML のうち、次のものはこのカタログに入っていない。必要なら元の XML（下記）を見ること。

- 技術者の氏名・資格の登録番号・電話番号（個人の情報なので意図して外している）
- 岩盤の区分（RQD、コア採取率、岩級区分、風化・変質・割れ目の区分など。岩盤のボーリングの約2割にある）
- 原位置試験（透水試験、孔内載荷試験、PS検層など）と、試錐機・ポンプなどの機材の情報
- 土質試験の結果（KuniJiban では柱状図とは別の XML。`samples` には試験の名前だけがある）
- 柱状図の様式や枠線など、表示のための情報
- Ver 2.10 のファイルの一部（約570本）の色調。色調名を仕様の `色調_色調名` ではなく Ver 1.10 と同じ `色調_状態` に書いていて、
  パーサ（boring-parser）がこの要素を読まないため `colors` に入っていない

## ID と鮮度

- `borehole_id` は KuniJiban の今の ID。KuniJiban は 2026年9〜10月に全件の ID を「旧 ID × 1000 ＋ ランダムな3桁」に振り直した。
  古い資料にある6桁の ID は `borehole_id` を 1000 で割って切り捨てた値にあたる（旧 ID ではもう KuniJiban から取得できない）
- 元の XML は `https://www.kunijiban.pwri.go.jp/viewer/refer/?data=boring&type=xml&id=<borehole_id>` で取れる
- `${BASE_URL}/freshness.json` の `checked_at` は、このカタログを作るときに KuniJiban の一覧を取った日時。
  今は公開のときにだけ確認していて、毎日の確認はしていない。`changed` が true なら、このカタログより新しい元データが KuniJiban にある
- KuniJiban の地盤情報は予告なく直されることがある（「利用上の留意点」）。このカタログは `checked_at` の時点の写しで、その後に KuniJiban で直された内容は反映されていない

## ライセンスと出典表示

- 利用条件: [KuniJiban 利用規約](https://www.kunijiban.pwri.go.jp/jp/terms.html)。複製・頒布・販売まで認められている
- 第三者に提供するときは「国土地盤情報検索サイト KuniJiban の地盤情報である」ことを表示する
- 地盤情報に著作権を設定してはいけない
- 表示例: 出典：国土地盤情報検索サイト「KuniJiban」（https://www.kunijiban.pwri.go.jp/）の地盤情報を加工して作成

## 変換手順

https://github.com/groovyjovy/portolan/tree/main/kunijiban
