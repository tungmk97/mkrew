from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from urllib.parse import urlparse
ALLOWED = {"api.example.com"}
def check_host(url: str) -> None:
    if urlparse(url).hostname not in ALLOWED:
        raise HTTPException(400)
@router.get("/fetch")
async def fetch(url: str):
    check_host(url)
    async with httpx.AsyncClient() as client:
        return (await client.get(url)).text
