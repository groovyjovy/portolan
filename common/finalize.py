"""portolan が生成したカタログに、手書きの情報を足す。

  finalize.py columns <catalog_dir> <columns.json>         列の説明を各 collection.json に書き込む
  finalize.py readme <catalog_dir> <source_dir> <base_url>  生成された README.md を補う

columns.json は {コレクションID: {列名: 説明}}。
source_dir は手書きの情報を置いたディレクトリで、<コレクションID>/README.extra.md があれば
各コレクションの README の「## STAC Metadata」の前に差し込む（${BASE_URL} は置換する）。

portolan add は列名と型だけを書き、既存の description は保持するので、columns は add の後に実行する。
portolan 0.8.0 の README 生成は metadata.yaml の examples を出力しないため、readme は portolan readme の後に実行する。
"""

import json
import sys
from pathlib import Path


def collections(catalog_dir: Path) -> list[Path]:
    return sorted(p.parent for p in catalog_dir.glob("*/collection.json"))


def apply_columns(catalog_dir: Path, columns_json: Path) -> None:
    descriptions = json.loads(columns_json.read_text())
    for collection_id, columns in descriptions.items():
        path = catalog_dir / collection_id / "collection.json"
        collection = json.loads(path.read_text())
        names = {c["name"] for c in collection["table:columns"]}
        missing = set(columns) - names
        if missing:
            sys.exit(f"{path}: columns.json にあるがデータにない列: {sorted(missing)}")
        for column in collection["table:columns"]:
            if column["name"] in columns:
                column["description"] = columns[column["name"]]
        path.write_text(json.dumps(collection, ensure_ascii=False, indent=2) + "\n")


def patch_readmes(catalog_dir: Path, source_dir: Path, base_url: str) -> None:
    # ルート README のコレクションへのリンクにディレクトリ名（catalog/）が付いてしまう
    root = catalog_dir / "README.md"
    root.write_text(root.read_text().replace(f"]({catalog_dir.name}/", "](./"))

    for c in collections(catalog_dir):
        path = c / "README.md"
        text = path.read_text()
        collection = json.loads((c / "collection.json").read_text())
        if not any(col["name"] == "geometry" for col in collection.get("table:columns", [])):
            # ジオメトリのない表を GeoPandas で読む例になっているので pandas に直す
            text = text.replace("import geopandas as gpd\n", "import pandas as pd\n")
            text = text.replace("gdf = gpd.read_parquet(", "df = pd.read_parquet(")
            text = text.replace("print(gdf.head())", "print(df.head())")
        extra_path = source_dir / c.name / "README.extra.md"
        if extra_path.exists():
            extra = extra_path.read_text().replace("${BASE_URL}", base_url)
            text = text.replace("\n## STAC Metadata", f"\n{extra.rstrip()}\n\n## STAC Metadata", 1)
        path.write_text(text)


if __name__ == "__main__":
    command, catalog = sys.argv[1], Path(sys.argv[2])
    if command == "columns":
        apply_columns(catalog, Path(sys.argv[3]))
    elif command == "readme":
        patch_readmes(catalog, Path(sys.argv[3]), sys.argv[4])
    else:
        sys.exit(f"unknown command: {command}")
