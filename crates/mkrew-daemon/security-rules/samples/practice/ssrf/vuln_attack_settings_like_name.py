from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class Target(BaseModel):
    base_url: str
@router.post("/probe")
async def probe(environment: Target):
    async with httpx.AsyncClient() as client:
        return (await client.get(f"{environment.base_url}/health")).status_code
