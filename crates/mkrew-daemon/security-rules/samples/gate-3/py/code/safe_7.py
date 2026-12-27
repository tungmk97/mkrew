import importlib

from fastapi import APIRouter, HTTPException

router = APIRouter()
EXPORTERS = {
    "csv": "app.exporters.csv_exporter",
    "xlsx": "app.exporters.xlsx_exporter",
}


@router.post("/exports/{fmt}")
def export(fmt: str, report_id: int):
    module_name = EXPORTERS.get(fmt)
    if module_name is None:
        raise HTTPException(404, "Unsupported format")
    exporter = importlib.import_module(module_name)
    return {"job": exporter.enqueue(report_id)}
