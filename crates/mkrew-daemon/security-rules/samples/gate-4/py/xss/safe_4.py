import io

import pandas as pd
from fastapi import APIRouter, File, UploadFile
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.post("/spreadsheet/view", response_class=HTMLResponse)
async def view_sheet(sheet: UploadFile = File(...)):
    frame = pd.read_csv(io.BytesIO(await sheet.read()), nrows=25)
    table = frame.to_html(index=False, escape=True)
    return f"<html><body>{table}</body></html>"
