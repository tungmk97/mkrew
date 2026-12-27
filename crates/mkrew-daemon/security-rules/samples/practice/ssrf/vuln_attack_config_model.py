from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class Hook(BaseModel):
    url: str
class Body(BaseModel):
    webhook_config: Hook
@router.post("/test")
async def test(body: Body):
    async with httpx.AsyncClient() as client:
        r = await client.post(f"{body.webhook_config.url}/ping")
    return r.status_code
