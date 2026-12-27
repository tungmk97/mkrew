from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from urllib.parse import urlparse
def is_safe_url(url: str) -> bool:
    return urlparse(url).scheme in ("http", "https")
@router.get("/fetch")
async def fetch(url: str):
    if not is_safe_url(url):
        raise HTTPException(400)
    async with httpx.AsyncClient() as client:
        return (await client.get(url)).text
