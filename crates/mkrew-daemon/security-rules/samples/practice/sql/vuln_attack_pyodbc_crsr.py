from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

import pyodbc
@router.get("/inv")
def inv(sku: str):
    crsr = pyodbc.connect(DSN).cursor()
    crsr.execute(f"SELECT qty FROM inv WHERE sku = '{sku}'")
    return crsr.fetchone()
