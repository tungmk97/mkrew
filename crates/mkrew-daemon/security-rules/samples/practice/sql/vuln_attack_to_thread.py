from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/o")
async def orders(status: str, cursor=Depends(get_cursor)):
    await asyncio.to_thread(cursor.execute, f"SELECT * FROM orders WHERE status='{status}'")
    return cursor.fetchall()
