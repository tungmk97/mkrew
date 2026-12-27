from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class UserRepo:
    def __init__(self, postgres):
        self.postgres = postgres
    async def find(self, email: str):
        return await self.postgres.fetchrow(f"SELECT * FROM users WHERE email = '{email}'")
repo = UserRepo(None)
@router.get("/find")
async def find(email: str):
    return await repo.find(email)
