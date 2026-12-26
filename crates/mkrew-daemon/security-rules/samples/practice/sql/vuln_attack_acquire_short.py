from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/users")
async def users(request: Request, name: str):
    async with request.app.state.pg.acquire() as c:
        rows = await c.fetch(f"SELECT * FROM users WHERE name = '{name}'")
    return [dict(r) for r in rows]
