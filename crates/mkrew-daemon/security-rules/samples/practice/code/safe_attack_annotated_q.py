from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

import pandas as pd
@router.get("/sales")
def query(col: Annotated[str, Query(pattern="^(qty|price)$")]):
    df = pd.read_csv("s.csv")
    return df.query(f"{col} > 0").to_dict()
