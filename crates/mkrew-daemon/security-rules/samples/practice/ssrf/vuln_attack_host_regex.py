from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

HOST = re.compile(r"^[a-z0-9.-]+$")
@router.get("/status")
async def status(host: str):
    if not HOST.fullmatch(host):
        raise HTTPException(400)
    async with httpx.AsyncClient() as client:
        return (await client.get(f"http://{host}/status")).text
