from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

import psycopg
@router.get("/r")
def r(city: str):
    with psycopg.connect(DSN) as cn:
        return cn.execute(f"SELECT * FROM shops WHERE city='{city}'").fetchall()
