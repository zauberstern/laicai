#!/usr/bin/env python3
"""Draws the picture in the README's "How it is built".

    python3 assets/art/architecture.py

writes architecture.drawio.svg beside this file. It is one file with two
readers: a browser shows the SVG, and draw.io opens the diagram stored
in its `content` attribute, so the picture can be edited by hand
afterwards. Both are produced from the boxes and arrows listed below.

The five brand marks are from Simple Icons (CC0). They belong to their
owners and are here only to say what laicai speaks to and is written in.
"""
import base64
from html import escape
from pathlib import Path

W, H = 1320, 770
IVORY, PAPER, COPPER, LIGHT, UMBER, INK = (
    "#F6F3EC", "#FBFAF6", "#B8693F", "#E3A57A", "#5A2E17", "#2B2724")
SERIF = "Georgia, 'Times New Roman', serif"
MONO = "ui-monospace, 'SF Mono', Menlo, Consolas, monospace"

# Brand marks: one path each on a 24 by 24 grid.
LOGOS = {
    "rust": "M23.8346 11.7033l-1.0073-.6236a13.7268 13.7268 0 00-.0283-.2936l.8656-.8069a.3483.3483 0 00-.1154-.578l-1.1066-.414a8.4958 8.4958 0 00-.087-.2856l.6904-.9587a.3462.3462 0 00-.2257-.5446l-1.1663-.1894a9.3574 9.3574 0 00-.1407-.2622l.49-1.0761a.3437.3437 0 00-.0274-.3361.3486.3486 0 00-.3006-.154l-1.1845.0416a6.7444 6.7444 0 00-.1873-.2268l.2723-1.153a.3472.3472 0 00-.417-.4172l-1.1532.2724a14.0183 14.0183 0 00-.2278-.1873l.0415-1.1845a.3442.3442 0 00-.49-.328l-1.076.491c-.0872-.0476-.1742-.0952-.2623-.1407l-.1903-1.1673A.3483.3483 0 0016.256.955l-.9597.6905a8.4867 8.4867 0 00-.2855-.086l-.414-1.1066a.3483.3483 0 00-.5781-.1154l-.8069.8666a9.2936 9.2936 0 00-.2936-.0284L12.2946.1683a.3462.3462 0 00-.5892 0l-.6236 1.0073a13.7383 13.7383 0 00-.2936.0284L9.9803.3374a.3462.3462 0 00-.578.1154l-.4141 1.1065c-.0962.0274-.1903.0567-.2855.086L7.744.955a.3483.3483 0 00-.5447.2258L7.009 2.348a9.3574 9.3574 0 00-.2622.1407l-1.0762-.491a.3462.3462 0 00-.49.328l.0416 1.1845a7.9826 7.9826 0 00-.2278.1873L3.8413 3.425a.3472.3472 0 00-.4171.4171l.2713 1.1531c-.0628.075-.1255.1509-.1863.2268l-1.1845-.0415a.3462.3462 0 00-.328.49l.491 1.0761a9.167 9.167 0 00-.1407.2622l-1.1662.1894a.3483.3483 0 00-.2258.5446l.6904.9587a13.303 13.303 0 00-.087.2855l-1.1065.414a.3483.3483 0 00-.1155.5781l.8656.807a9.2936 9.2936 0 00-.0283.2935l-1.0073.6236a.3442.3442 0 000 .5892l1.0073.6236c.008.0982.0182.1964.0283.2936l-.8656.8079a.3462.3462 0 00.1155.578l1.1065.4141c.0273.0962.0567.1914.087.2855l-.6904.9587a.3452.3452 0 00.2268.5447l1.1662.1893c.0456.088.0922.1751.1408.2622l-.491 1.0762a.3462.3462 0 00.328.49l1.1834-.0415c.0618.0769.1235.1528.1873.2277l-.2713 1.1541a.3462.3462 0 00.4171.4161l1.153-.2713c.075.0638.151.1255.2279.1863l-.0415 1.1845a.3442.3442 0 00.49.327l1.0761-.49c.087.0486.1741.0951.2622.1407l.1903 1.1662a.3483.3483 0 00.5447.2268l.9587-.6904a9.299 9.299 0 00.2855.087l.414 1.1066a.3452.3452 0 00.5781.1154l.8079-.8656c.0972.0111.1954.0203.2936.0294l.6236 1.0073a.3472.3472 0 00.5892 0l.6236-1.0073c.0982-.0091.1964-.0183.2936-.0294l.8069.8656a.3483.3483 0 00.578-.1154l.4141-1.1066a8.4626 8.4626 0 00.2855-.087l.9587.6904a.3452.3452 0 00.5447-.2268l.1903-1.1662c.088-.0456.1751-.0931.2622-.1407l1.0762.49a.3472.3472 0 00.49-.327l-.0415-1.1845a6.7267 6.7267 0 00.2267-.1863l1.1531.2713a.3472.3472 0 00.4171-.416l-.2713-1.1542c.0628-.0749.1255-.1508.1863-.2278l1.1845.0415a.3442.3442 0 00.328-.49l-.49-1.076c.0475-.0872.0951-.1742.1407-.2623l1.1662-.1893a.3483.3483 0 00.2258-.5447l-.6904-.9587.087-.2855 1.1066-.414a.3462.3462 0 00.1154-.5781l-.8656-.8079c.0101-.0972.0202-.1954.0283-.2936l1.0073-.6236a.3442.3442 0 000-.5892zm-6.7413 8.3551a.7138.7138 0 01.2986-1.396.714.714 0 11-.2997 1.396zm-.3422-2.3142a.649.649 0 00-.7715.5l-.3573 1.6685c-1.1035.501-2.3285.7795-3.6193.7795a8.7368 8.7368 0 01-3.6951-.814l-.3574-1.6684a.648.648 0 00-.7714-.499l-1.473.3158a8.7216 8.7216 0 01-.7613-.898h7.1676c.081 0 .1356-.0141.1356-.088v-2.536c0-.074-.0536-.0881-.1356-.0881h-2.0966v-1.6077h2.2677c.2065 0 1.1065.0587 1.394 1.2088.0901.3533.2875 1.5044.4232 1.8729.1346.413.6833 1.2381 1.2685 1.2381h3.5716a.7492.7492 0 00.1296-.0131 8.7874 8.7874 0 01-.8119.9526zM6.8369 20.024a.714.714 0 11-.2997-1.396.714.714 0 01.2997 1.396zM4.1177 8.9972a.7137.7137 0 11-1.304.5791.7137.7137 0 011.304-.579zm-.8352 1.9813l1.5347-.6824a.65.65 0 00.33-.8585l-.3158-.7147h1.2432v5.6025H3.5669a8.7753 8.7753 0 01-.2834-3.348zm6.7343-.5437V8.7836h2.9601c.153 0 1.0792.1772 1.0792.8697 0 .575-.7107.7815-1.2948.7815zm10.7574 1.4862c0 .2187-.008.4363-.0243.651h-.9c-.09 0-.1265.0586-.1265.1477v.413c0 .973-.5487 1.1846-1.0296 1.2382-.4576.0517-.9648-.1913-1.0275-.4717-.2704-1.5186-.7198-1.8436-1.4305-2.4034.8817-.5599 1.799-1.386 1.799-2.4915 0-1.1936-.819-1.9458-1.3769-2.3153-.7825-.5163-1.6491-.6195-1.883-.6195H5.4682a8.7651 8.7651 0 014.907-2.7699l1.0974 1.151a.648.648 0 00.9182.0213l1.227-1.1743a8.7753 8.7753 0 016.0044 4.2762l-.8403 1.8982a.652.652 0 00.33.8585l1.6178.7188c.0283.2875.0425.577.0425.8717zm-9.3006-9.5993a.7128.7128 0 11.984 1.0316.7137.7137 0 01-.984-1.0316zm8.3389 6.71a.7107.7107 0 01.9395-.3625.7137.7137 0 11-.9405.3635z",
    "mcp": "M13.85 0a4.16 4.16 0 0 0-2.95 1.217L1.456 10.66a.835.835 0 0 0 0 1.18.835.835 0 0 0 1.18 0l9.442-9.442a2.49 2.49 0 0 1 3.541 0 2.49 2.49 0 0 1 0 3.541L8.59 12.97l-.1.1a.835.835 0 0 0 0 1.18.835.835 0 0 0 1.18 0l.1-.098 7.03-7.034a2.49 2.49 0 0 1 3.542 0l.049.05a2.49 2.49 0 0 1 0 3.54l-8.54 8.54a1.96 1.96 0 0 0 0 2.755l1.753 1.753a.835.835 0 0 0 1.18 0 .835.835 0 0 0 0-1.18l-1.753-1.753a.266.266 0 0 1 0-.394l8.54-8.54a4.185 4.185 0 0 0 0-5.9l-.05-.05a4.16 4.16 0 0 0-2.95-1.218c-.2 0-.401.02-.6.048a4.17 4.17 0 0 0-1.17-3.552A4.16 4.16 0 0 0 13.85 0m0 3.333a.84.84 0 0 0-.59.245L6.275 10.56a4.186 4.186 0 0 0 0 5.902 4.186 4.186 0 0 0 5.902 0L19.16 9.48a.835.835 0 0 0 0-1.18.835.835 0 0 0-1.18 0l-6.985 6.984a2.49 2.49 0 0 1-3.54 0 2.49 2.49 0 0 1 0-3.54l6.983-6.985a.835.835 0 0 0 0-1.18.84.84 0 0 0-.59-.245",
    "claude": "m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z",
    "prometheus": "M12 0C5.373 0 0 5.372 0 12c0 6.627 5.373 12 12 12s12-5.373 12-12c0-6.628-5.373-12-12-12zm0 22.46c-1.885 0-3.414-1.26-3.414-2.814h6.828c0 1.553-1.528 2.813-3.414 2.813zm5.64-3.745H6.36v-2.046h11.28v2.046zm-.04-3.098H6.391c-.037-.043-.075-.086-.111-.13-1.155-1.401-1.427-2.133-1.69-2.879-.005-.025 1.4.287 2.395.511 0 0 .513.119 1.262.255-.72-.843-1.147-1.915-1.147-3.01 0-2.406 1.845-4.508 1.18-6.207.648.053 1.34 1.367 1.387 3.422.689-.951.977-2.69.977-3.755 0-1.103.727-2.385 1.454-2.429-.648 1.069.168 1.984.894 4.256.272.854.237 2.29.447 3.201.07-1.892.395-4.652 1.595-5.605-.529 1.2.079 2.702.494 3.424.671 1.164 1.078 2.047 1.078 3.716a4.642 4.642 0 01-1.11 2.996c.792-.149 1.34-.283 1.34-.283l2.573-.502s-.374 1.538-1.81 3.019z",
    "docker": "M13.983 11.078h2.119a.186.186 0 00.186-.185V9.006a.186.186 0 00-.186-.186h-2.119a.185.185 0 00-.185.185v1.888c0 .102.083.185.185.185m-2.954-5.43h2.118a.186.186 0 00.186-.186V3.574a.186.186 0 00-.186-.185h-2.118a.185.185 0 00-.185.185v1.888c0 .102.082.185.185.185m0 2.716h2.118a.187.187 0 00.186-.186V6.29a.186.186 0 00-.186-.185h-2.118a.185.185 0 00-.185.185v1.887c0 .102.082.185.185.186m-2.93 0h2.12a.186.186 0 00.184-.186V6.29a.185.185 0 00-.185-.185H8.1a.185.185 0 00-.185.185v1.887c0 .102.083.185.185.186m-2.964 0h2.119a.186.186 0 00.185-.186V6.29a.185.185 0 00-.185-.185H5.136a.186.186 0 00-.186.185v1.887c0 .102.084.185.186.186m5.893 2.715h2.118a.186.186 0 00.186-.185V9.006a.186.186 0 00-.186-.186h-2.118a.185.185 0 00-.185.185v1.888c0 .102.082.185.185.185m-2.93 0h2.12a.185.185 0 00.184-.185V9.006a.185.185 0 00-.184-.186h-2.12a.185.185 0 00-.184.185v1.888c0 .102.083.185.185.185m-2.964 0h2.119a.185.185 0 00.185-.185V9.006a.185.185 0 00-.184-.186h-2.12a.186.186 0 00-.186.186v1.887c0 .102.084.185.186.185m-2.92 0h2.12a.185.185 0 00.184-.185V9.006a.185.185 0 00-.184-.186h-2.12a.185.185 0 00-.184.185v1.888c0 .102.082.185.185.185M23.763 9.89c-.065-.051-.672-.51-1.954-.51-.338.001-.676.03-1.01.087-.248-1.7-1.653-2.53-1.716-2.566l-.344-.199-.226.327c-.284.438-.49.922-.612 1.43-.23.97-.09 1.882.403 2.661-.595.332-1.55.413-1.744.42H.751a.751.751 0 00-.75.748 11.376 11.376 0 00.692 4.062c.545 1.428 1.355 2.48 2.41 3.124 1.18.723 3.1 1.137 5.275 1.137.983.003 1.963-.086 2.93-.266a12.248 12.248 0 003.823-1.389c.98-.567 1.86-1.288 2.61-2.136 1.252-1.418 1.998-2.997 2.553-4.4h.221c1.372 0 2.215-.549 2.68-1.009.309-.293.55-.65.707-1.046l.098-.288Z",
}

# Our own glyphs, stroked, on the same grid.
GLYPHS = {
    "door": "M5 21V11a7 7 0 0 1 14 0v10M9 21v-9a3 3 0 0 1 6 0v9M3 21h18",
    "guard": "M12 3l7 3v5c0 4.5-3 8-7 10-4-2-7-5.5-7-10V6zM9 12l2 2 4-4",
    "lens": "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13zM15.5 15.5L21 21",
    "rules": "M12 4v16M7 20h10M5 7h14M5 7l-2.5 6a2.5 2.5 0 0 0 5 0zM19 7l-2.5 6a2.5 2.5 0 0 0 5 0z",
    "book": "M4 5a2 2 0 0 1 2-2h13v15H6a2 2 0 0 0-2 2zM4 20a2 2 0 0 0 2 2h13v-4M8 8h7M8 11h7",
    "notary": "M12 3a5 5 0 0 0-3 9v3h6v-3a5 5 0 0 0-3-9zM6 18h12v3H6z",
    "floor": "M3 9h18M3 15h18M3 21h18M8 9v6M16 9v6M12 15v6M5 15v6M19 15v6M3 9V5h18v4",
    "dice": "M4 4h16v16H4zM8.5 8.5h.01M15.5 8.5h.01M12 12h.01M8.5 15.5h.01M15.5 15.5h.01",
    "person": "M12 4a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zM5 21a7 7 0 0 1 14 0",
    "auditor": "M5 3h10l4 4v14H5zM15 3v4h4M8.5 14l2.5 2.5 4.5-5",
    "server": "M4 4h16v6H4zM4 14h16v6H4zM7.5 7h.01M7.5 17h.01",
}

# (id, x, y, w, h, crate, title, lines, glyph)
ROOMS = [
    ("wire", 324, 110, 140, 380, "laicai-wire", "The door",
     ["MCP over stdio", "and HTTP.", "", "Each answer is cut", "down to declared", "fields, scrubbed,", "and held until its", "record is on disk."], "door"),
    ("flow", 494, 110, 160, 170, "laicai-flow", "The guard",
     ["A signed pass: one", "client, named tools.", "A policy people read."], "guard"),
    ("lens", 684, 110, 160, 170, "laicai-lens", "The lens",
     ["Looks through funds", "inside funds. Returns,", "limits, what-ifs."], "lens"),
    ("gate", 494, 320, 350, 170, "laicai-gate", "The rules",
     ["Withholding tax, cost basis, split ratios, promises", "to private funds. What passes is reserved, and", "posts only when a person says so."], "rules"),
    ("book", 874, 110, 150, 380, "laicai-book", "The book",
     ["Double entry in", "integers. Nothing", "is created and", "nothing is lost.", "", "A journal on disk", "that survives the", "power going out."], "book"),
    ("seal", 324, 516, 700, 64, "laicai-seal", "The notary",
     ["Logs every answer in a Merkle tree and signs it. The receipt leaves with the answer."], "notary"),
    ("core", 324, 600, 700, 56, "laicai-core", "The floor",
     ["Money as integers, typed ids, hashing, canonical JSON. Every other room stands on it."], "floor"),
]
OUTSIDE = [
    ("agents", 20, 150, 180, 210, "Agents",
     ["Claude, or anything", "else that speaks MCP.", "", "They read and they", "propose. They never", "post."], ["claude", "mcp"]),
    ("vendors", 20, 440, 180, 142, "Other servers",
     ["Another vendor's MCP", "tools, shown only while", "they are as approved."], ["server"]),
    ("reviewer", 1130, 150, 170, 150, "A person",
     ["Reads what an agent", "proposed, and approves", "or declines."], ["person"]),
    ("auditor", 1130, 340, 170, 150, "An auditor",
     ["Checks any receipt,", "years later, with one", "public key."], ["auditor"]),
    ("ops", 1130, 530, 170, 142, "Operators",
     ["Runs the binary or the", "container and watches", "/metrics."], ["prometheus", "docker"]),
]
# (id, from, to, label, points, where the label sits)
ARROWS = [
    ("ask", "agents", "wire", "ask, propose", [(200, 230), (324, 230)], (250, 221)),
    ("answer", "wire", "agents", "answer + receipt", [(324, 330), (200, 330)], (250, 348)),
    ("proxy", "vendors", "wire", "proxy", [(200, 470), (324, 470)], (250, 461)),
    ("in", "wire", "flow", "", [(464, 195), (494, 195)], None),
    ("read", "flow", "lens", "", [(654, 195), (684, 195)], None),
    ("look", "lens", "book", "", [(844, 195), (874, 195)], None),
    ("propose", "flow", "gate", "a proposal", [(574, 280), (574, 320)], (618, 305)),
    ("reserve", "gate", "book", "", [(844, 405), (874, 405)], None),
    ("post", "reviewer", "book", "approve", [(1130, 225), (1024, 225)], (1090, 216)),
    ("log", "gate", "seal", "every answer", [(669, 490), (669, 516)], (720, 508)),
    ("receipt", "seal", "wire", "receipt", [(394, 516), (394, 490)], (426, 508)),
    ("verify", "seal", "auditor", "verify", [(1024, 548), (1090, 548), (1090, 415), (1130, 415)], (1090, 486)),
]
SIM = ("laicai-sim runs all of the above from a seed, with misbehaving agents and a failing disk, "
       "and checks every rule after each step. A failing seed replays exactly.")


def icon_svg(name, colour):
    if name in LOGOS:
        return f'<path fill="{colour}" d="{LOGOS[name]}"/>'
    return (f'<path fill="none" stroke="{colour}" stroke-width="1.5" stroke-linecap="round" '
            f'stroke-linejoin="round" d="{GLYPHS[name]}"/>')


def placed(name, x, y, size, colour):
    return f'<g transform="translate({x} {y}) scale({size / 24:.4f})">{icon_svg(name, colour)}</g>'


def text(x, y, body, size, colour, family=SERIF, weight="400", anchor="start", style="normal"):
    return (f'<text x="{x}" y="{y}" font-family="{family}" font-size="{size}" font-weight="{weight}" '
            f'font-style="{style}" text-anchor="{anchor}" fill="{colour}">{escape(body)}</text>')


def svg_body():
    out = [f'<rect width="{W}" height="{H}" fill="{IVORY}"/>',
           '<defs><marker id="tip" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" '
           f'orient="auto-start-reverse"><path d="M0 0L10 5L0 10z" fill="{UMBER}"/></marker></defs>',
           # The building, with an arch for a roof line.
           f'<rect x="300" y="40" width="750" height="640" rx="18" fill="{PAPER}" stroke="{UMBER}" stroke-width="2"/>',
           text(324, 82, "laicai", 28, UMBER, weight="700"),
           text(990, 80, "written in Rust", 13, INK, anchor="end", style="italic"),
           placed("rust", 1000, 63, 24, INK),
           f'<rect x="24" y="700" width="{W - 48}" height="50" rx="10" fill="none" stroke="{COPPER}" '
           'stroke-width="1.5" stroke-dasharray="6 5"/>',
           placed("dice", 40, 713, 24, COPPER),
           text(76, 730, SIM, 13, INK, style="italic")]
    for _, x, y, w, h, crate, title, lines, glyph in ROOMS:
        out.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="10" fill="{IVORY}" stroke="{COPPER}" stroke-width="1.5"/>')
        if h < 100:  # a strip: everything on one line
            out.append(placed(glyph, x + 14, y + h / 2 - 12, 24, COPPER))
            out.append(text(x + 50, y + h / 2 - 3, title, 17, UMBER, weight="700"))
            out.append(text(x + 50, y + h / 2 + 14, crate, 11, COPPER, family=MONO))
            out.append(text(x + 170, y + h / 2 + 5, lines[0], 13, INK))
            continue
        out.append(placed(glyph, x + 14, y + 14, 30, COPPER))
        out.append(text(x + 14, y + 68, title, 19, UMBER, weight="700"))
        out.append(text(x + 14, y + 85, crate, 11, COPPER, family=MONO))
        for i, line in enumerate(lines):
            out.append(text(x + 14, y + 110 + i * 18, line, 13, INK))
    for _, x, y, w, h, title, lines, icons in OUTSIDE:
        out.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="10" fill="{UMBER}"/>')
        for i, name in enumerate(icons):
            out.append(placed(name, x + 14 + i * 38, y + 14, 26, LIGHT))
        out.append(text(x + 14, y + 64, title, 18, IVORY, weight="700"))
        for i, line in enumerate(lines):
            out.append(text(x + 14, y + 86 + i * 17, line, 12.5, IVORY))
    for _, _, _, label, points, at in ARROWS:
        d = "M" + "L".join(f"{x} {y}" for x, y in points)
        out.append(f'<path d="{d}" fill="none" stroke="{UMBER}" stroke-width="1.8" marker-end="url(#tip)"/>')
        if label:
            out.append(f'<text x="{at[0]}" y="{at[1]}" font-family="{SERIF}" font-size="12" font-style="italic" '
                       f'text-anchor="middle" fill="{UMBER}" stroke="{PAPER if 300 < at[0] < 1050 else IVORY}" '
                       f'stroke-width="4" paint-order="stroke">{escape(label)}</text>')
    return "\n".join(out)


def image_style(name, colour):
    one = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{icon_svg(name, colour)}</svg>'
    return "shape=image;aspect=fixed;image=data:image/svg+xml," + base64.b64encode(one.encode()).decode()


def drawio():
    cells = ['<mxCell id="0"/>', '<mxCell id="1" parent="0"/>']

    def box(cid, x, y, w, h, value, style):
        cells.append(f'<mxCell id="{cid}" value="{escape(value, quote=True)}" style="{style}" vertex="1" parent="1">'
                     f'<mxGeometry x="{x}" y="{y}" width="{w}" height="{h}" as="geometry"/></mxCell>')

    common = "whiteSpace=wrap;html=1;rounded=1;arcSize=6;fontFamily=Georgia;align=left;verticalAlign=top;spacing=12;"
    box("building", 300, 40, 750, 640, "<b style='font-size:22px'>laicai</b>",
        common + f"spacingLeft=24;fillColor={PAPER};strokeColor={UMBER};strokeWidth=2;fontColor={UMBER};")
    box("rust", 1000, 63, 24, 24, "", image_style("rust", INK))
    for cid, x, y, w, h, crate, title, lines, glyph in ROOMS:
        strip = h < 100
        value = (f"<b style='font-size:16px'>{title}</b> <font face='monospace' color='{COPPER}'>{crate}</font>"
                 + ("&nbsp; " if strip else "<br>") + " ".join(l for l in lines if l))
        box(cid, x, y, w, h, value, common + f"spacingLeft={44 if strip else 12};spacingTop={0 if strip else 44};"
            f"fillColor={IVORY};strokeColor={COPPER};strokeWidth=1.5;fontColor={INK};")
        box(cid + "-icon", x + 14, y + (h / 2 - 12 if strip else 14), 26, 26, "", image_style(glyph, COPPER))
    for cid, x, y, w, h, title, lines, icons in OUTSIDE:
        box(cid, x, y, w, h, f"<b style='font-size:16px'>{title}</b><br>" + " ".join(l for l in lines if l),
            common + f"spacingTop=40;fillColor={UMBER};strokeColor=none;fontColor={IVORY};")
        for i, name in enumerate(icons):
            box(f"{cid}-icon{i}", x + 14 + i * 38, y + 14, 26, 26, "", image_style(name, LIGHT))
    box("sim", 24, 700, W - 48, 50, SIM, common + f"dashed=1;fillColor=none;strokeColor={COPPER};fontStyle=2;"
        f"fontColor={INK};spacingLeft=52;verticalAlign=middle;")
    box("sim-icon", 40, 713, 24, 24, "", image_style("dice", COPPER))
    for cid, src, dst, label, points, _ in ARROWS:
        mid = "".join(f'<mxPoint x="{x}" y="{y}"/>' for x, y in points[1:-1])
        cells.append(f'<mxCell id="{cid}" value="{escape(label)}" style="endArrow=block;html=1;rounded=0;strokeColor={UMBER};'
                     f'strokeWidth=1.8;fontFamily=Georgia;fontStyle=2;fontColor={UMBER};labelBackgroundColor={PAPER};" '
                     f'edge="1" parent="1" source="{src}" target="{dst}"><mxGeometry relative="1" as="geometry">'
                     f'<mxPoint x="{points[0][0]}" y="{points[0][1]}" as="sourcePoint"/>'
                     f'<mxPoint x="{points[-1][0]}" y="{points[-1][1]}" as="targetPoint"/>'
                     + (f'<Array as="points">{mid}</Array>' if mid else "") + '</mxGeometry></mxCell>')
    return ('<mxfile host="app.diagrams.net"><diagram name="How laicai is built" id="laicai">'
            f'<mxGraphModel dx="{W}" dy="{H}" grid="0" page="0" math="0" shadow="0"><root>'
            + "".join(cells) + '</root></mxGraphModel></diagram></mxfile>')


def main():
    title = "How laicai is built"
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" '
           f'aria-label="{title}" content="{escape(drawio(), quote=True)}">\n<title>{title}</title>\n{svg_body()}\n</svg>\n')
    Path(__file__).with_name("architecture.drawio.svg").write_text(svg)


if __name__ == "__main__":
    main()
