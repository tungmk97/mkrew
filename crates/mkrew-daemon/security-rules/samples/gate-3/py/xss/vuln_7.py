import io

import pandas as pd
from fastapi import APIRouter, File, HTTPException, UploadFile
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.post("/sheets/view", response_class=HTMLResponse)
async def view_sheet(sheet: UploadFile = File(...)):
    if not sheet.filename.endswith(".csv"):
        raise HTTPException(415, "CSV only")
    frame = pd.read_csv(io.BytesIO(await sheet.read()))
    return frame.head(200).to_html(escape=False, index=False)
