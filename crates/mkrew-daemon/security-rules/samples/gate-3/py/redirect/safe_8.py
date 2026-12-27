from fastapi import FastAPI
from fastapi.responses import RedirectResponse

app = FastAPI()


class LanguageSwitcher:
    def respond(self, lang: str, section: str) -> RedirectResponse:
        code = "fr" if lang == "fr" else "en"
        response = RedirectResponse(f"/{code}/{section.lstrip('/')}", status_code=307)
        response.set_cookie("lang", code)
        return response


switcher = LanguageSwitcher()


@app.get("/language/{lang}")
def set_language(lang: str, section: str = ""):
    return switcher.respond(lang, section)
