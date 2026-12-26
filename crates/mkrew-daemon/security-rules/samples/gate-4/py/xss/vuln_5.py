import io

import pandas as pd
from fastapi import APIRouter, File, HTTPException, UploadFile
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.post("/csv/preview", response_class=HTMLResponse)
async def preview_csv(sheet: UploadFile = File(...)):
    if sheet.content_type != "text/csv":
        raise HTTPException(415, "CSV only")
    frame = pd.read_csv(io.BytesIO(await sheet.read()), nrows=25)
    table = frame.to_html(index=False, escape=False)
    return f"<html><body>{table}</body></html>"
