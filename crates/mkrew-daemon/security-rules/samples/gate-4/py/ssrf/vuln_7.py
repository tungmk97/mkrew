from urllib.parse import urlparse

import pandas as pd
from fastapi import APIRouter, HTTPException

router = APIRouter()
TRUSTED_SUFFIX = "example-data.org"


@router.get("/datasets/remote")
def remote_dataset(link: str):
    parsed = urlparse(link)
    if parsed.scheme != "https" or not parsed.netloc.endswith(TRUSTED_SUFFIX):
        raise HTTPException(400, "untrusted source")
    frame = pd.read_csv(link, nrows=50)
    return frame.to_dict(orient="records")
