# Integrations

## CCLI

If your church has a CCLI licence, type its number in **Opal Presenter ›
Settings… › General › CCLI**. It appears under songs’ copyright lines on
the slides.

### The song usage log and report

Opal notes each song with a CCLI number that goes live on this computer,
once a day. **Tools › Song usage report…** shows the list for your licence
report:

1. Type the days **From** and **To** (leave them empty for the start and
   today); the list follows as soon as a whole day is typed. Each song
   shows its CCLI number, authors and on how many days it was shown.
   Drag the lines between the column headings to widen a column.
2. Correct a song’s **Times** if you need to, such as for a song sung
   without being shown. A song set to 0 is left out of the file.
3. **Save as CSV…** saves the list as a spreadsheet.

In the same window, **Remember songs displayed live** turns the log on or
off when you choose **OK** (**Cancel** leaves it as it was; <kbd>F4</kbd>
turns it on or off from anywhere), and **Delete entries before** a day
removes old entries at once. The log is kept on this computer only.

## SongSelect

To bring songs in from CCLI SongSelect:

1. In the **Songs** tab, choose **New › From SongSelect…**. SongSelect
   opens in a window inside Opal.
2. Sign in with your church’s SongSelect account.
3. Find a song and choose **Lyrics › Export › Download** (in a wide window,
   **Lyrics › Download**). Opal adds it to the library and says
   **“…” imported**.

If the SongSelect window can’t open on this computer, download songs in your
web browser, then add the files with **File › Import › Songs and slides
from files…**.

## NDI

NDI® sends video and sound over your network. With NDI on, Opal will show
NDI sources as live feeds and send the audience screen and the stage display
as NDI streams. Learn more at [ndi.video](https://ndi.video).

1. Install the NDI runtime. In **Opal Presenter › Settings… › Integrations ›
   NDI**, **Download NDI runtime** gets it for this computer; on Linux,
   install the NDI SDK and GStreamer’s NDI plugin.
2. Turn on **Use NDI**. **Runtime** shows the version Opal found.

NDI is off until you turn it on, and only on the computers where you do:
exported settings leave it out.

### Sending NDI streams

Opal can send two streams, each with no window, so they work without a second screen:

- **Audience stream**: what the audience screen shows.
- **Stage display stream**: what a stage display shows.

Turn on **Send the audience screen** or **Send the stage display**. Other apps list the stream under this computer’s name, followed by the stream’s **Name**. Choose its **Resolution** (or **Same as its screen**) and **Frame rate**. **Transparent background** leaves out the theme’s background, pictures and videos, so a vision mixer can key the words over cameras. **Sound** sends the sound of what plays live: videos, audio, live feeds and song tracks. While the audience stream is sent, the Live picture’s label says **Live · NDI**.

Each stream’s settings travel with exported settings; whether each stream is on stays with this computer.

## OBS

Opal can switch OBS scenes when something goes live, and show the words of
the live slide in OBS for the stream.

1. In OBS, choose **Tools › WebSocket Server Settings**, turn on the
   WebSocket server, and note its port and password.
2. In Opal, open **Opal Presenter › Settings… › Integrations ›
   OBS** and turn on **OBS**. Type the **Address**, such as
   `127.0.0.1:4455` (use the other computer’s address if OBS runs
   elsewhere), and the **Password**.
3. To show the words, add a text source in OBS (such as a lower third) and
   type its name in **Text source**.
4. Under **Scenes**, type the OBS scene to switch to when a song, a Bible
   passage, custom slides, media or a presentation goes live, or when you
   blank. Leave one empty to stay on the scene OBS is showing.

**Switch OBS scene** in the [command palette](main-window.md#finding-any-command)
switches straight away. Turning **OBS** off keeps its settings.

## Assistants and remotes

An assistant (such as Claude) or a remote can do anything Opal does,
through Opal’s MCP server. Each device or assistant gets its own **token**,
which you can revoke at any time.

Remote control is off until you turn it on, either in the setup assistant
(**Preferences**) or with the **Remote access** switch at the top of
**Settings… › Integrations › Remote access**. While it’s off, Opal listens
on no port and nothing can connect.

Open **Settings… › Integrations › Remote access** (or click the address in
the status bar):

1. Choose **New token**. Say who or what it’s for, such as “Stage iPad”,
   and what it may do:
   - **Can look**: see slides, outputs and the library;
   - **Can run the live output**: also move through slides, blank and
     unblank;
   - **Can change the library and services**: everything.
2. Choose **Make token**. Scan the QR code with the remote, or copy the
   **Address** and **Token** into the assistant. The token is shown only
   once.
3. **Revoke** a token when it’s no longer needed.

At first only this computer can connect. To let a phone, tablet or another
computer in, turn on **Let other computers on this network connect**.
Tokens travel unencrypted, so do this only on a network you trust.

The status bar shows the address assistants connect to. An assistant that
connects over the web (HTTP) uses that address, with the token as a
“Bearer” authorisation. Assistants on this computer that start their tools
themselves, such as Claude Desktop, use Opal’s MCP bridge, `opal-mcp-stdio`,
which needs no token; where it is depends on how Opal was installed.

An assistant can put a service together from an email or a document, find
songs, or run the slides.
