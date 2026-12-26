import io

import pandas as pd
import requests
from fastapi import FastAPI, File, HTTPException, UploadFile

app = FastAPI()


@app.post("/catalog/enrich")
async def enrich(sheet: UploadFile = File(...)):
    frame = pd.read_csv(io.BytesIO(await sheet.read()))
    if "spec_url" not in frame.columns or len(frame) > 50:
        raise HTTPException(400, "Need spec_url column and at most 50 rows")
    specs = []
    for link in frame["spec_url"].dropna():
        reply = requests.get(link, timeout=5)
        specs.append({"url": link, "status": reply.status_code, "body": reply.text[:200]})
    return {"specs": specs}
