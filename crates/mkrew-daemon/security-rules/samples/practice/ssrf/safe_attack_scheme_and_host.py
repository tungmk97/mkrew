from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from urllib.parse import urlparse
ALLOWED = {"api.example.com"}
@router.get("/fetch")
async def fetch(url: str):
    p = urlparse(url)
    if not (p.scheme == "https" and p.hostname in ALLOWED):
        raise HTTPException(400)
    async with httpx.AsyncClient() as client:
        return (await client.get(url)).text
