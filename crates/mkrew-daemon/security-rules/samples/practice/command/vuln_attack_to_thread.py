from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.post("/ping")
async def ping(host: str):
    proc = await asyncio.to_thread(subprocess.run, f"ping -c 1 {host}", shell=True, capture_output=True)
    return {"code": proc.returncode}
