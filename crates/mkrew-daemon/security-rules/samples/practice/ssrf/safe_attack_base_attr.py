from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from app.core import settings
client = httpx.AsyncClient()
@router.get("/u/{uid}")
async def u(uid: str):
    url = "{}/users/{}".format(settings.API_URL, uid)
    return (await client.get(url)).json()
