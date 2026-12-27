from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/grep")
async def grep(term: str):
    cmd = ["grep", "-r", "-e"]
    cmd.append(term)
    cmd.append("/srv/logs")
    proc = await asyncio.create_subprocess_exec(*cmd)
    await proc.wait()
