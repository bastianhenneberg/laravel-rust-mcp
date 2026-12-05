# Laravel Rust MCP Access

MCP für Anwendungen mit [Laravel for Rust](https://laravel.com/rust/docs): Clients wie Claude Code melden sich mit einem persönlichen Token an und handeln als dessen Benutzer. Ein Token tut nie mehr als sein Benutzer, erreicht nur die Bereiche, die sein Inhaber gewählt hat, und jeder Aufruf, der etwas ändert, steht im Protokoll.

Das ist ein Community-Paket. Laravel stellt es nicht her, pflegt es nicht und empfiehlt es nicht. English: [README.md](https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/README.md).

```rust,ignore
use laravel_rust_mcp_access::{Area, McpAccessServiceProvider};

pub const NOTES: Area = Area::new("notes", "Notes");

providers.add(McpAccessServiceProvider::new([NOTES], tools()));
routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
```

- **Ein Token ist sein Benutzer.** Es erreicht nur die Bereiche, die sein Inhaber gewählt hat, und dort nur, was der Benutzer selbst darf. Das entscheidet deine Anwendung mit ihren eigenen Rechten.
- **Sichere Tokens.** Gespeichert als SHA-256, in konstanter Zeit verglichen, mit Ablauf, auf Wunsch nur zum Lesen, höchstens 20 wirksame je Inhaber.
- **Werkzeuge sind deine Seiten.** Jedes Werkzeug tut, was eine Seite deiner Anwendung tut, mit demselben Code und derselben Policy.
- **Alles, was sich ändert, steht im Protokoll,** in derselben Transaktion, ohne Passwörter, Schlüssel und andere Geheimnisse.
- **Schalter für die Installation.** MCP als Ganzes und jeder Bereich an, nur lesen oder aus, auf der Einstellungsseite des Pakets, als JSON oder in der Konsole.
- **Alle Tokens im Blick.** Seiten mit jedem Token und dem Protokoll, vom Server gefiltert, sortiert und geblättert. Jeder sieht nur die Inhaber, die deine Anwendung ihn sehen lässt.

## Voraussetzungen

- Rust 1.99 oder neuer
- `laravel-rust` 0.2 mit einem Datenbanktreiber und die Tabelle `features` (`laravel::feature::table!()`), in der die Schalter liegen
- Eine Tabelle `users`, oder was sonst deine Tokens hält. Die Tests laufen auf PostgreSQL.

| Feature | Standard | Was es tut |
| --- | --- | --- |
| `ui` | nein | Die Einstellungsseite, mit Inertia gerendert, und `laravel mcp-access:ui`. Ohne es antworten dieselben Routen mit JSON. |

## 1. Installieren

```sh
cargo add laravel-rust-mcp-access                # Endpunkt, Tokens, Protokoll und JSON-Routen
cargo add laravel-rust-mcp-access --features ui  # mit den Seiten
```

Mit `ui` danach `laravel mcp-access:ui` ausführen: Der Befehl schreibt die Seiten nach `resources/js` (siehe [Seiten](#seiten)).

Die Seiten bauen auf den [shadcn/ui](https://ui.shadcn.com)-Komponenten deiner Anwendung auf: `badge`, `button`, `checkbox`, `dialog`, `field`, `input`, `label`, `radio-group` und `switch`. Fehlt eine, schreibt der Befehl nichts und nennt die, die du hinzufügen musst:

```sh
npx shadcn@latest add badge button checkbox dialog field input label radio-group switch
```

## 2. Provider registrieren

Deklariere die Bereiche, auf die ein Token beschränkt werden kann, in der Reihenfolge deiner Seiten, und gib sie mit deinen Werkzeugen dem Provider:

```rust,ignore
use laravel_rust_mcp_access::{Area, McpAccessServiceProvider};

pub const NOTES: Area = Area::new("notes", "Notes");
// Diesen erreicht ein Token nur, wenn sein Inhaber ihn ankreuzt...
pub const ADMIN: Area = Area::new("admin", "Administration").opt_in();

Application::configure()
    .with_providers(|providers| {
        providers.add(McpAccessServiceProvider::new([NOTES, ADMIN], tools()));
    })
```

Die Beschriftungen dürfen Schlüssel deiner Übersetzungen sein. `secret_fields(["iban"])` hält weitere Felder aus dem Protokoll, `max_tokens_per_holder(5)` ändert die Grenze von 20 und `max_lookups_at_once(200)` die 100 Tokens einer Adresse, die gleichzeitig nachgeschlagen werden.

## 3. Migrieren

```sh
laravel migrate
```

Das legt `mcp_tokens` und `mcp_actions` an.

## 4. Benutzer anbinden

Implementiere `McpHolder` für den, der Tokens hält, meist dein Benutzermodell:

```rust,ignore
use laravel_rust_mcp_access::{Area, McpHolder, USER};

impl McpHolder for User {
    async fn mcp_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }

        User::query().find(id).await
    }

    fn mcp_holder_id(&self) -> i64 {
        self.id
    }

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    // Bei jeder Anfrage geprüft: Was den Benutzer aus dem Browser aussperrt, sperrt auch seine Tokens aus.
    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    fn reaches(&self, area: &Area) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(*area != ADMIN || self.is_admin))
    }
}
```

`speaking`, `translate` und `translate_errors` sind freiwillig: Sie führen eine Anfrage in der Sprache des Benutzers aus und übersetzen die Texte des Pakets (Schlüssel wie `mcp-access.not_found`) und die Meldungen der Validierung.

Tokens und Protokolleinträge halten Art und Schlüssel des Inhabers statt eines Fremdschlüssels, damit das Protokoll lesbar bleibt, wenn ein Konto weg ist. Lösche die Tokens eines Kontos mit ihm: Rufe `revoke_all_of(USER, &ids)` überall auf, wo Konten gelöscht werden.

Benutzer müssen nicht die einzigen Inhaber sein. Eine andere Art, etwa ein Dienstkonto, das nur über Tokens arbeitet, implementiert `McpHolder` ebenfalls, mit eigenem `holder_kind` und einem `mcp_holder`, der nur für diese Art antwortet. Ein Enum über beide Arten, das `McpHolder` implementiert, indem es fragt, welche es ist, ist dann das, womit Endpunkt und Werkzeuge arbeiten (`routes::<Actor>`, `Tool<Actor>`).

## 5. Was nur deine Anwendung weiß

Deine Werkzeuge, wer sich um MCP kümmern darf, und wessen Tokens er sieht. Hänge den Endpunkt zu den API-Routen, die keine Sitzung halten und kein CSRF-Token prüfen, und die Token-Seiten und die Einstellungen unter die Präfixe und hinter die Prüfungen deiner Wahl:

```rust,ignore
.with_routing(|routing, _| {
    routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
    routing.web(|route| {
        route
            .prefix("/admin")
            .middleware(RequirePermission::<User>::new(MANAGE_MCP))
            .group(laravel_rust_mcp_access::admin_routes);
        route
            .prefix("/super-admin")
            .middleware(ensure_super_admin)
            .group(laravel_rust_mcp_access::settings_routes);
    });
})
```

Wessen Tokens und Protokolleinträge jemand auf den Token-Seiten sieht und wessen Tokens er widerrufen darf, beantwortet deine Anwendung über `McpAdministration` (siehe [Tokens verwalten](#tokens-verwalten)). Eine Anwendung, deren einzige Inhaber ihre Benutzer sind und in der jeder nur seine eigenen Tokens verwaltet, gibt `OwnTokens` an:

```rust,ignore
McpAccessServiceProvider::new([NOTES], tools()).administered_by(OwnTokens::<User>::new())
```

Ohne eines von beiden zeigen die Token-Seiten nichts.

## 6. Einschalten

Der Endpunkt antwortet, solange das Feature-Flag `mcp-access` an ist, und das ist es von Anfang an. Schaltest du es aus, antwortet der Endpunkt mit `404`, als gäbe es den Pfad nicht, und kein Werkzeug antwortet; die Tokens bleiben und wirken wieder, sobald es wieder an ist:

```rust,ignore
laravel::feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
```

`laravel mcp-access:disable` und `laravel mcp-access:enable` tun dasselbe, ebenso die Einstellungsseite. Die Seiten zur Token-Verwaltung und die Einstellungen liegen nicht hinter dem Schalter: Tokens lassen sich auch bei ausgeschaltetem MCP widerrufen, und MCP lässt sich wieder einschalten.

Neben dem Schalter halten die Einstellungen jeden Bereich an, nur lesend oder aus (`McpSettings`, gespeichert unter `mcp-access_areas`). Aus- und wieder Einschalten lässt sie, wie sie waren. Ein Zustand, den diese Version nicht lesen kann, etwa von einer neueren Version oder von Hand geschrieben, schaltet seinen Bereich aus, und Zustände, die nicht als Zuordnung, als ausgeschaltetes Flag, nicht als JSON oder gar nicht mehr gespeichert sind, schalten jeden Bereich aus, mit einer Warnung im Log, bis die Einstellungen gespeichert werden. Zustände, die nicht als JSON oder gar nicht mehr gespeichert sind, ersetzt das erste Lesen durch `"unreadable"`, das jeden Bereich aus hält; die anderen bleiben, wie sie sind. Nur wo nie Zustände gespeichert wurden, ist jeder Bereich an. `mcp-access_areas_stored` hält fest, dass welche gespeichert wurden, gesetzt beim ersten Lesen über `McpSettings` (Einstellungsseite, Ausgeben eines Tokens, jede MCP-Anfrage), auch für Zustände einer früheren Version. Bis dahin gelten Zustände, die kaputtgehen oder gelöscht werden, als nie gespeichert, und jeder Bereich ist an: Eine Anwendung, die nur `feature::all()` liest, etwa für ihre geteilten Features, speichert die Zustände ohne diesen Vermerk.

`laravel_rust_mcp_access::menu()` liefert die Seiten des Pakets, die du eingehängt hast, für dein Menü, mit Textschlüssel, Link und Flag. Zeige jede jedem, der die Prüfung besteht, hinter die du sie gehängt hast.

## Seiten

Mit dem Feature `ui` kommen die Seiten mit der Crate. Führe `laravel mcp-access:ui` nach der Installation und nach jedem Update aus: Der Befehl schreibt sie nach `resources/js/pages/vendor/mcp-access` und `resources/js/vendor/mcp-access`, ersetzt, was eine frühere Version dort geschrieben hat, und Vite baut sie mit deinen eigenen Seiten. Checke die Dateien ein.

Der Befehl ersetzt und entfernt nur Dateien, die mit seiner Zeile `// Generated by laravel-rust-mcp-access …` beginnen. Eine eigene Datei, wo eine Seite hingehört, oder ein symbolischer Link auf dem Weg dorthin hält ihn an, bevor er etwas schreibt, mit einer Meldung, die den Pfad nennt; eine eigene Datei in diesen Ordnern bleibt, wo sie ist.

Damit kein Update unbemerkt bleibt, schreib einen Test:

```rust,ignore
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_mcp_access::assert_ui_current("resources/js");
}
```

Solange die Kopie nicht zur Crate passt, scheitert er mit einer Meldung, die die Dateien nennt und mit ``Run `laravel mcp-access:ui`.`` endet.

Die Seiten importieren die Komponenten von shadcn/ui aus `@/components/ui`, wo shadcn sie in jeder Anwendung ablegt, und bringen Seitenkopf, Formularabschnitte und Dialoge selbst mit. Ihre Listen zeichnet die Tabelle deiner Anwendung, damit sie aussehen wie alle deine Listen: Rendere die Seiten und Komponenten des Pakets in `McpAccessUi` und gib ihm deine Tabelle.

```tsx
import { McpAccessUi } from '@/vendor/mcp-access/ui';

<McpAccessUi DataTable={DataTable}>{page}</McpAccessUi>
```

`DataTable` bekommt `McpTableProps` aus derselben Datei: Spalten, Zeilen, eine Beschriftung, den Text für keine Zeilen, und mit `query` und `pages` sortiert, filtert und blättert der Server die Liste. Ihre `filters` kommen als Daten, `McpTableFilter`, eine Auswahl unter Optionen oder ein Tag, damit deine Tabelle sie mit ihren eigenen Filtern zeichnet. Außerdem brauchen die Seiten `react` 19 und `@inertiajs/react` 3.

Nach einer Änderung flasht das Paket einen Toast, `flash.toast`, dessen `message` ein Schlüssel seiner Texte ist, etwa `mcp-access.tokens.revoked`. Ein Toast erscheint auf der Seite, zu der die Änderung führt, deshalb liegen nur die Texte der Toasts in `@/vendor/mcp-access/toasts` (`toasts`, nach Sprache), klein genug, um mit jeder Seite zu laden; die übrigen Texte kommen mit den Seiten. Schlag den Schlüssel eines Toasts dort nach, wenn deine Übersetzungen keinen haben.

Neben den Seiten für Tokens, Protokoll und Einstellungen hat `vendor/mcp-access/components/McpTokens` den `McpTokensSection`, die eigenen Tokens eines Benutzers mit einem Dialog für ein neues und dem neuen, einmal gezeigt, und `McpTokenList` für die Liste eines Administrators. `vendor/mcp-access/components/McpActions` hat `McpActionLog`, das Protokoll dessen, was Tokens getan haben, und `McpActionsSection`, die letzten eigenen Einträge eines Benutzers. Das Paket bringt seine Texte auf Deutsch und Englisch mit (`vendor/mcp-access/i18n`); jeden Text kannst du unter demselben Schlüssel in den Übersetzungen überschreiben, die deine Seiten teilen.

## Der Endpunkt

`POST /mcp` spricht Streamable HTTP ohne Sitzungen und antwortet immer mit JSON. Er bietet `tools/list` und `tools/call` in Protokollversion 2026-07-28 und, für ältere Clients, in 2025-11-25 und 2025-06-18. Jede Anfrage wird nach den Regeln ihrer Version geprüft:

- 2026-07-28 (`server/discover`): Jede Anfrage nennt im `_meta` ihre Version und die Fähigkeiten des Clients, und ihre Header `MCP-Protocol-Version`, `Mcp-Method` und, bei `tools/call`, `Mcp-Name` (im Klartext oder als `=?base64?…?=`) sagen dasselbe wie der Body, jeder einmal. Sonst bekommt sie `400`: `-32020` für einen Header, `-32602` für `_meta`. Jedes Ergebnis nennt im `_meta` den Server, als `APP_NAME` deiner Anwendung, und `tools/list` darf nur der Client dieses Tokens behalten und nicht über den Augenblick hinaus (`ttlMs: 0`, `cacheScope: "private"`), weil Bereiche und Schalter entscheiden, was darin steht.
- 2025-11-25 und 2025-06-18 beginnen mit `initialize`; jede Anfrage danach nennt ihre Version in `MCP-Protocol-Version`.
- Eine Version, die der Server nicht spricht, bekommt `400` mit `-32022`, den Versionen, die er spricht, und der verlangten. Ein Body, der kein JSON ist, bekommt `400` mit `-32700`.

- Ein fehlendes, falsches oder abgelaufenes Token, oder ein Benutzer, der MCP nicht mehr nutzen darf, bekommt `401` mit `WWW-Authenticate: Bearer realm="mcp"`, gleich aus jedem Grund. Die Grenze von 30 falschen Tokens pro Minute zählt je Adresse, wie `request.ip()` sie liefert: Darüber bekommt jedes Token `429` mit `Retry-After`, ohne nachgeschlagen zu werden, auch funktionierende, und die Grenze gibt alle zwei Sekunden einen Versuch zurück. Jedes falsche Token zählt, auch eines, das über der Grenze nachgeschlagen wurde, weil es im selben Moment wie andere kam: Nach einem Schwall bleibt eine Adresse so lange gesperrt, wie ihre Fehlversuche verlangen, etwa zwei Sekunden für jeden über der Grenze. Außerdem werden von einer Adresse höchstens 100 Tokens gleichzeitig nachgeschlagen: Weitere im selben Moment bekommen ebenfalls `429`, auch funktionierende. Ein funktionierendes Token gibt seinen Platz zurück, wenn es nachgeschlagen ist, Clients, die von einer Adresse parallel schicken, etwa Agenten hinter einem NAT, kommen also bis zu dieser Zahl durch. Ein falsches behält seinen Platz, und die Plätze kommen über die Minute zurück, gleichzeitig geschickte Rateversuche halten also nach etwa 100 Abfragen an. Eine Anfrage mit mehr als einem `Authorization`-Header bekommt ebenfalls `401`: Ein Proxy dazwischen hat vielleicht einen anderen gelesen.
- Ein Token stellt bis zu 50 Anfragen je Minute, notfalls die ganze Minute auf einmal; darüber bekommt es `429` mit `Retry-After`, den Sekunden, bis es weitergehen darf. Bodies sind auf 256 KB begrenzt, und die Anfrage eines Browsers von einem anderen Ursprung bekommt `403`.
- Ein Werkzeug, das das Token nicht nutzen darf, antwortet genau wie eines, das es nicht gibt.

## Werkzeuge

Ein Werkzeug implementiert `Tool<User>`: seinen Namen (`bereich_aktion`), seinen Bereich, seinen `Effect`, eine Beschreibung in der Sprache des Benutzers, das JSON Schema seiner Argumente und `call`. Prüfe dieselbe Policy wie der Handler der Seite, bevor du die Argumente liest, und lies sie dann mit `arguments::<T>()`, das die Regeln von `T` anwendet wie ein Formular (Regeln, die eine Anfrage brauchen, etwa `current_password`, laufen nicht). Fehler werden zur Antwort an den Client: `404` als „nicht gefunden“, `403` als fehlendes Recht, `InvalidInput` als Meldungen je Feld, alles andere als interner Fehler, der gemeldet und nicht gezeigt wird.

Die Wirkung sagt, was ein Aufruf tut: `Effect::Reads`, `Creates` (bei jedem Aufruf etwas Neues, etwa einen Datensatz oder eine Mail), `Updates` (setzt etwas auf das, was die Argumente sagen) oder `Deletes`. Tokens, die nur lesen dürfen, sehen nur lesende Werkzeuge, jeder Aufruf der anderen wird protokolliert, und Clients erfahren daraus, ob ein Werkzeug nur liest, etwas überschreiben oder entfernen kann und ob ein zweiter Aufruf gefahrlos ist (`readOnlyHint`, `destructiveHint`, `idempotentHint`), damit sie den Benutzer nur fragen, wenn es darauf ankommt. Jedes Werkzeug meldet `openWorldHint: false`: Es arbeitet mit den Daten der Anwendung, nicht in einer offenen Welt wie eine Websuche.

`call` bekommt auch die Anfrage, mit der der Aufruf kam, als `McpRequest`. Sein `extract::<T>()` liefert, was ein Handler als Parameter vom Typ `T` bekäme, etwa `Passwords<User>`, um einen Link zu schicken.

## Das Protokoll

Ein Werkzeug, das mehr tut als lesen, läuft in einer Transaktion zusammen mit seinem Eintrag in `mcp_actions` (`McpAction`), und ein Aufruf, der scheitert, wird nach dem Rollback protokolliert. Der Eintrag behält nur die Argumente, die das Schema des Werkzeugs deklariert, ohne Geheimnisse, nach Rails' `filter_parameters` und dem OWASP Logging Cheat Sheet. Ein Feld ist geheim, gleich in welcher Schreibung, wenn sein Name `passw`, `passphrase`, `secret`, `token`, `crypt`, `credential`, `authorization`, `bearer`, `cookie` oder `certificate` enthält; wenn eines seiner Wörter `pwd`, `apikey`, `otp`, `totp`, `pin`, `jwt`, `salt`, `ssn`, `cvv`, `cvc`, `sid`, `dsn` oder `mnemonic` ist; wenn es auf das Wort `key` oder `code` endet (`api_key`, `privateKey`, `recovery_codes`), aber nicht nach einem Wort wie `primary`, `sort`, `zip` oder `status`; oder wenn es eine Sitzung nennt (`session`, `session_id`, aber nicht `session_count`). Seine Texte und Zahlen werden zu `[removed]`, auch verschachtelte, während `true`, `false` und `null` bleiben, damit ein Schalter wie `password_reset` noch zu sehen ist. Lange Texte werden gekürzt, alles über 4 KB durch seine Größe ersetzt. Rufe `prune(before)` aus einer geplanten Aufgabe auf, um die Einträge vor `before` zu löschen; einer von genau dann bleibt.

Eine Änderung, die ein Mensch im Browser an einem Inhaber vornimmt, der nur über Tokens arbeitet, gehört ins selbe Protokoll, damit es die ganze Geschichte dieses Inhabers erzählt: `record_from_browser(&me, &holder, "service_accounts_update", arguments)` schreibt einen Eintrag mit der Quelle `Web`, ohne Token und mit `me` unter `by` in seinen Argumenten. Nur Einträge mit der Quelle `Web` werden so gelesen: In einem Eintrag über ein Token ist `by` ein Argument wie jedes andere.

## Tokens verwalten

Die Token-Seiten fragen deine Anwendung über die `McpAdministration`, die du `administered_by` gibst, bevor sie einen Filter lesen oder ein Token anfassen:

```rust,ignore
impl McpAdministration for Administration {
    type Admin = User;

    async fn visible(&self, admin: &User) -> laravel::Result<Visible> {
        // Die aller außer den Super-Admins, in der Abfrage der Liste selbst...
        let hidden = User::query().filter(User::is_super_admin.eq(true)).select_column(User::id);
        Ok(Visible::Except(vec![HolderIds::new(USER, hidden)]))
    }

    async fn describe(
        &self,
        admin: &User,
        holders: Vec<Holder>,
        asking: Asking,
    ) -> laravel::Result<HashMap<Holder, Described>> {
        // Die Inhaber, die es noch gibt und die `admin` sehen darf: ihr Name, wo man sie sieht, und ob
        // `admin` ihre Tokens widerrufen darf...
    }
}
```

- `visible` sagt, von wessen Tokens und Einträgen jemand erfahren darf: `Everyone`, alle `Except` die Inhaber, die eine Abfrage auswählt, oder `Only` einige. Listen, ihre Zahlen und ihre Filter lassen alle anderen weg.
- `describe` benennt die Inhaber auf einer Seite. Einen, den es weglässt, lässt auch die Seite weg, und das Widerrufen seiner Tokens oder die Frage nach ihm per ID antwortet `404`. Einen mit `may_revoke: false` zeigt sie ohne Knopf, und Widerrufen antwortet `403`. Ob widerrufen werden darf, wird nur mit `Asking::Revoking` gefragt: Das Protokoll fragt `Asking::Names` und zahlt nicht dafür.
- `may_name_without_tokens`, `kind_label`, `made_by` und `revoked` haben Vorgaben: Ein Filter behält den Namen eines Inhabers nur, solange er ein Token hat, neben dem Namen steht keine Art, das Protokoll zeigt, wer im Browser etwas geändert hat, mit seinem Namen, und nach dem Widerrufen geschieht nichts weiter.

In URLs und Filtern steht ein Inhaber als `<art>:<id>`, etwa `user:5`.

## Tokens

`issue(&user, NewToken { .. })` macht ein Token und gibt es einmal im Klartext zurück, als `cm_<id>_<geheimnis>`. Stelle vorher fest, dass der Fragende der Benutzer ist, etwa mit seinem Passwort. Die Fehler von `issue` sind die Meldungen des Frameworks unter `name` für einen leeren oder mehr als 255 Zeichen langen Namen und die Texte `NAME_INVISIBLE` (Steuer- oder unsichtbare Zeichen, Zeilentrenner oder leer wirkende Zeichen im Namen), `AREAS_REQUIRED`, `AREA_CLOSED` und `TOO_MANY_TOKENS`; der Name wird ohne Leerraum an den Enden gespeichert. `MESSAGES` führt jeden Fehler des Pakets mit einem Namen auf, etwa `mcp_access_area_closed`; übersetze über diese Namen, denn der englische Text darf sich in einem Patch ändern. `Issued` lässt das Token aus seiner Debug-Ausgabe weg und `McpRequest` seine Header, sodass keins von beiden es in eine Logzeile schreibt. `tokens_of(&user)` listet die Tokens eines Benutzers, und `ListedToken` ist ein Token, wie eine Seite es zeigt, mit der URL, die es widerruft.

## Die Routen

| Methode | Pfad | Mit `ui` | Als JSON |
| --- | --- | --- | --- |
| POST | `/mcp` | – | der Endpunkt, unter den API-Routen |
| GET | `/mcp/settings` | die Einstellungsseite | die Schalter und jeder Bereich mit seinem Zustand |
| PUT | `/mcp/settings` | zurück zur Seite | die Schalter, wie gespeichert |
| GET | `/mcp/tokens` | die Tokens aller | die Tokens mit Filtern und Seiten |
| DELETE | `/mcp/tokens/{mcp_token}` | zurück, mit Toast | 204 |
| DELETE | `/mcp/holders/{kind}/{id}/tokens` | zurück, mit Toast | 204 |
| GET | `/mcp/actions` | das Protokoll | die Einträge mit Filtern und Seiten |

`routes` hängt `/mcp` ein, `admin_routes` die Token-Seiten und `settings_routes` die Einstellungen.

`/mcp/settings` nimmt `{ "enabled": true, "areas": { "notes": "read_only" } }`; ein nicht genannter Bereich ist an, ein Name, den kein Bereich hat, wird übergangen. Ein Client, der JSON verlangt (`Accept: application/json`), bekommt immer JSON.

## Konsole

| Befehl | Was er tut |
| --- | --- |
| `laravel mcp-access:issue-token <benutzer> <name> --area <bereich>… [--expires month\|quarter\|year\|never] [--read-only]` | Gibt einem Benutzer ein Token und zeigt es einmal. |
| `laravel mcp-access:tokens [--user <benutzer>]` | Listet die Tokens, das neueste zuerst. |
| `laravel mcp-access:revoke-token <id>` | Widerruft ein Token. |
| `laravel mcp-access:log [--limit <n>]` | Zeigt die letzten Einträge des Protokolls. |
| `laravel mcp-access:enable` / `laravel mcp-access:disable` | Schaltet MCP an oder aus. |
| `laravel mcp-access:ui` | Schreibt die Seiten nach `resources/js` (mit `ui`). |

Ein Token aus der Konsole erreicht nicht mehr, als sein Benutzer darf, wie eines von einer Seite.

## Ohne Inertia

Lass das Feature `ui` aus: Endpunkt und Werkzeuge brauchen es nicht, die Routen der Einstellungen und der Token-Verwaltung antworten mit JSON (siehe [Die Routen](#die-routen)), und die Rust-Funktionen des Kerns tragen eigene Seiten. Die Tokens eines Benutzers in einer einfachen HTML-View `resources/views/tokens/index.html`, und ein neues, einmal gezeigt:

```rust,ignore
use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::{View, data, view};
use laravel_rust_mcp_access::{Expiry, NewToken, issue, tokens_of};

pub async fn index(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let tokens = tokens_of(&me).await?;

    Ok(view("tokens.index", data! { tokens }))
}

pub async fn store(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let new = NewToken { name: "Laptop".into(), expiry: Expiry::Quarter, read_only: true, areas: vec!["notes".into()] };
    // Das Geheimnis steht dieses eine Mal in `plain`, danach nie wieder.
    let issued = issue(&me, new).await?;

    Ok(view("tokens.created", data! { plain => issued.plain }))
}
```

Für die Tokens aller und das Protokoll nehmen `oversight::tokens::list` und `oversight::actions::list` das `Visible`, das dein `McpAdministration` antwortet, und einen Filter, wie die Seiten.

## Aktualisieren

Nach `cargo update` mit `ui` `laravel mcp-access:ui` ausführen, damit die Seiten in `resources/js` zur neuen Version passen; `assert_ui_current` scheitert, bis das geschehen ist.

## Grenzen

- **Die Token-Grenze zählt ab dem ersten Token.** Ausstellen zählt und legt an unter einer Sperre auf die Tokens des Inhabers, Anfragen im selben Moment warten also aufeinander. Ein Inhaber ohne jedes Token hat noch nichts zu sperren: Mehrere erste Tokens, im selben Augenblick ausgestellt, können über einer Grenze enden, die kleiner ist als ihre Zahl.
- **An den Rate-Limiter des Frameworks gebunden.** Die Grenze für gleichzeitige Abfragen nimmt und gibt Plätze mit `Bucket` aus `laravel-rust-cache`, das das Framework mitbringt, aber nicht re-exportiert. Das Paket verlangt dieselbe Version wie `laravel-rust`, es ist also die Kopie des Frameworks und zählt im Standard-Cache der Anwendung; geprüft wird das mit jeder Version des Frameworks. Falsche Tokens zählen mit `laravel::rate_limit`, das seine 30 Versuche auf einmal erlaubt und dann alle zwei Sekunden einen zurückgibt. Mit dem Datenbank-Cache kosten gleichzeitige Tokens einer Adresse jedes rund 50 Cache-Abfragen und bis zu rund 200, wenn Hunderte zusammen kommen, weil sich die Plätze, die sie nehmen und zurückgeben, gegenseitig verändern; ein Token, dessen Platz oder Fehlversuch deshalb nicht gezählt werden kann, bekommt `429` mit `Retry-After: 1`.
- **Keine Sitzungen, keine Benachrichtigungen.** Der Endpunkt beantwortet jede Anfrage für sich; ungefragt schickt er nichts.
- **Clients ab Mitte 2025.** Die Protokollversion 2025-03-26 bietet er nicht an: Ein Client, der nur diese spricht, etwa einer auf dem TypeScript-SDK vor 1.13, bekommt von `initialize` 2025-11-25 zurück und hört dort mit seiner eigenen Meldung auf. Eine Anfrage nach `initialize` ohne `MCP-Protocol-Version` bekommt `400` mit `-32020`.

## Entwickeln

```sh
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-features --locked             # braucht PostgreSQL unter DATABASE_URL
cargo test --no-default-features --locked      # ohne die Seiten
cargo deny check
scripts/rust-like-ci.sh                        # die Rust-Jobs der CI mit deren Rust-Versionen, in Docker, mit eigenem PostgreSQL
npm ci && npm run types:check && npm run check && npm test   # die Seiten, gegen Platzhalter für shadcn/ui
```

## Lizenz

MIT. Siehe `LICENSE`.
