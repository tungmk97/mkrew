from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/badge")
def badge(label: str):
    svg = f'<svg xmlns="http://www.w3.org/2000/svg"><text>{label}</text></svg>'
    return Response(svg, media_type="image/svg+xml")
