from fastapi import FastAPI
from fastapi.responses import RedirectResponse

app = FastAPI()


class LanguageSwitcher:
    def __init__(self, fallback: str):
        self.fallback = fallback

    def respond(self, lang: str, page: str) -> RedirectResponse:
        response = RedirectResponse(page or self.fallback, status_code=307)
        response.set_cookie("lang", "fr" if lang == "fr" else "en")
        return response


switcher = LanguageSwitcher("/")


@app.get("/language/{lang}")
def set_language(lang: str, page: str = ""):
    if page.startswith("//"):
        page = ""
    return switcher.respond(lang, page)
