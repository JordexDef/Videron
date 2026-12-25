//! Same immutable upstream pins as the Go client's internal/voicetranscribe
//! assets.go and stream_assets_manifest.go. Native libraries are extracted from
//! Alpha Cephei's PyPI wheels. No Python or package manager is run at install.
use super::{Package, Pin};

pub(super) const MAC: Package = Package {
    path: "vosk/runtime-0.3.44-macos-universal",
    url: "https://files.pythonhosted.org/packages/44/19/5e8299237bc2005c3d155d3b48adba6fd6484465ad5c970302fc1d37947d/vosk-0.3.44-py3-none-macosx_10_6_universal2.whl",
    pin: Pin(
        4710953,
        "029d0b3d6a5cff874c575b8a5814a4cccfb37608cff52e846c02a8c67a882801",
    ),
    prefix: "vosk/",
    entries: &[(
        "libvosk.dyld",
        Pin(
            12533472,
            "82fdfba0dde392a7dbba70f9c1a17f6e3da27a50444a9f53939508525a1e6fdf",
        ),
    )],
};

pub(super) const LINUXARM: Package = Package {
    path: "vosk/runtime-0.3.45-linux-arm64",
    url: "https://files.pythonhosted.org/packages/a4/23/3130a69fa0bf4f5566a52e415c18cd854bf561547bb6505666a6eb1bb625/vosk-0.3.45-py3-none-manylinux2014_aarch64.whl",
    pin: Pin(
        2368543,
        "54efb47dd890e544e9e20f0316413acec7f8680d04ec095c6140ab4e70262704",
    ),
    prefix: "vosk/",
    entries: &[(
        "libvosk.so",
        Pin(
            7496288,
            "0e9df29f060a93cf3df3263a4d3635e1b75688a5fd84e86ade1599372e3c9597",
        ),
    )],
};

pub(super) const LINUXAMD: Package = Package {
    path: "vosk/runtime-0.3.45-linux-amd64",
    url: "https://files.pythonhosted.org/packages/fc/ca/83398cfcd557360a3d7b2d732aee1c5f6999f68618d1645f38d53e14c9ff/vosk-0.3.45-py3-none-manylinux_2_12_x86_64.manylinux2010_x86_64.whl",
    pin: Pin(
        7173758,
        "25e025093c4399d7278f543568ed8cc5460ac3a4bf48c23673ace1e25d26619f",
    ),
    prefix: "vosk/",
    entries: &[(
        "libvosk.so",
        Pin(
            25986496,
            "85c4654de3acdeb99abab86eeb2a6e603927d37089597c0fcc33d8638dc2ccaf",
        ),
    )],
};

pub(super) const WINDOWS: Package = Package {
    path: "vosk/runtime-0.3.45-windows-amd64",
    url: "https://files.pythonhosted.org/packages/c0/4c/deb0861f7da9696f8a255f1731bb73e9412cca29c4b3888a3fcb2a930a59/vosk-0.3.45-py3-none-win_amd64.whl",
    pin: Pin(
        13997596,
        "6994ddc68556c7e5730c3b6f6bad13320e3519b13ce3ed2aa25a86724e7c10ac",
    ),
    prefix: "vosk/",
    entries: &[
        (
            "libgcc_s_seh-1.dll",
            Pin(
                606425,
                "201bf8a54ebb490f93ea4beb20740a483bf67036b90b5720f32d0c746a72d1e9",
            ),
        ),
        (
            "libstdc++-6.dll",
            Pin(
                26619146,
                "a1d96a848a567d7657e152cfe92e2fd62da412968cc11ec8bdb04bf20ebc5747",
            ),
        ),
        (
            "libvosk.dll",
            Pin(
                26447872,
                "9331c2f6a32cf77141af27c9750e79532718f51bbc2e3cea3c60f14ca4251e4e",
            ),
        ),
        (
            "libwinpthread-1.dll",
            Pin(
                366907,
                "92caeb8a4ea281c674003462a233f3b445b685b0a6f93eb11254feda2dda9cde",
            ),
        ),
    ],
};

// Only paths from the two manifests below are requested. Each file
// must match the independent upstream size and SHA-256 inside the ZIP.
pub(super) const VOSK_MIRROR: &str =
    "https://huggingface.co/Derur/vosk-models/resolve/37dc70ef4113af6334f5ae178cbe3eb6ae199b72/stt";

pub(super) const ENGLISH: Package = Package {
    path: "vosk/vosk-model-small-en-us-0.15",
    url: "https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip",
    pin: Pin(
        41205931,
        "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498",
    ),
    prefix: "vosk-model-small-en-us-0.15/",
    entries: &[
        (
            "README",
            Pin(
                199,
                "c0cf286e4f7783306c5f6469b37db69228fb16803b03cae661edb2d7bba64ebb",
            ),
        ),
        (
            "am/final.mdl",
            Pin(
                15962575,
                "75370a0137f9daf8f469dedd7daa4513ae7a621f03240c6e512e2b50b656a7b6",
            ),
        ),
        (
            "conf/mfcc.conf",
            Pin(
                131,
                "1e2228006d01d805ad1c267fee9f79709ca87ac51bd82b0e3f5c69ba543f0fc4",
            ),
        ),
        (
            "conf/model.conf",
            Pin(
                290,
                "8f14cb1eeb07c762c371db648c6be688d347236155ca0f64fb13b6567a8ce81f",
            ),
        ),
        (
            "graph/Gr.fst",
            Pin(
                24013795,
                "023c8b7e30704a9e37765c635c252e608a02f361235bf94abdcf2a5225d85b20",
            ),
        ),
        (
            "graph/HCLr.fst",
            Pin(
                22416994,
                "5caafba3081e1646545ac6bff0dd7a318e53dcbdc86f237909ce1d2ac1293d34",
            ),
        ),
        (
            "graph/disambig_tid.int",
            Pin(
                102,
                "9ad87cc166d0998f08f758f47a6223a120dfffcbee805c4849c3aa5e6bb3c0fc",
            ),
        ),
        (
            "graph/phones/word_boundary.int",
            Pin(
                1761,
                "da199d9c991e0e84681ddbb34627b915b26302d50a8fdaa23c51e2bc3a50b5c3",
            ),
        ),
        (
            "ivector/final.dubm",
            Pin(
                168048,
                "8c5d7dd69d2122313baaf19f61f35dd3fa18b70c62ac0687e311e1c46e6daca7",
            ),
        ),
        (
            "ivector/final.ie",
            Pin(
                8288887,
                "3f37faf90c375b9e4740b569398b5829ed9cc07d19be6d441f72c3b71d7efcc6",
            ),
        ),
        (
            "ivector/final.mat",
            Pin(
                44975,
                "ddd83586dc5f928cda8738b922c85ffe38fc789cb5f9151a712ca12f37265382",
            ),
        ),
        (
            "ivector/global_cmvn.stats",
            Pin(
                1080,
                "33be09afcc80059847a275c3d043b51f1ab954c7c2438ddbbf4745e8ba144ff9",
            ),
        ),
        (
            "ivector/online_cmvn.conf",
            Pin(
                95,
                "a2f3571754b64297cb7efb2e7ca3df61995c5a45fcbb97188f90613552bb2dfe",
            ),
        ),
        (
            "ivector/splice.conf",
            Pin(
                35,
                "9f0c5f7c82d18eaf25d8bce470efa9f7741f88411fe428774bc0a9bb69a24756",
            ),
        ),
    ],
};

pub(super) const RUSSIAN: Package = Package {
    path: "vosk/vosk-model-small-ru-0.22",
    url: "https://alphacephei.com/vosk/models/vosk-model-small-ru-0.22.zip",
    pin: Pin(
        46236750,
        "961d5ff98a17f4aa6de69864d0aa71fa5bac682301d2b5d17a3f24c5c99a46d4",
    ),
    prefix: "vosk-model-small-ru-0.22/",
    entries: &[
        (
            "README",
            Pin(
                660,
                "b662517cacda14945e159538d6dd8faff23bd706e024c4fb338b6013c9939b9e",
            ),
        ),
        (
            "am/final.mdl",
            Pin(
                15862383,
                "36d67b53dc90d96ea48097f9e17e7c5937689ad76cb8bed25091317bbaf25919",
            ),
        ),
        (
            "conf/mfcc.conf",
            Pin(
                131,
                "1e2228006d01d805ad1c267fee9f79709ca87ac51bd82b0e3f5c69ba543f0fc4",
            ),
        ),
        (
            "conf/model.conf",
            Pin(
                289,
                "dd7178da0e99fdbe489816c1e9702c3daa28e02accacc2993e0becb7af33b80c",
            ),
        ),
        (
            "graph/Gr.fst",
            Pin(
                32288259,
                "189b4f67c69eb34b9d8b47b12f184665e5445667ca5264579b61c6b9eb2cef1e",
            ),
        ),
        (
            "graph/HCLr.fst",
            Pin(
                32993810,
                "0b096f4676f306aa3e60d2244ef1e24c5c699b8794acf3c3946b59bcc9dca831",
            ),
        ),
        (
            "graph/disambig_tid.int",
            Pin(
                25,
                "c3af3dbc5eb301c4b282480d785c04b1642a8db83210a12332e9790e50146fd2",
            ),
        ),
        (
            "graph/phones/word_boundary.int",
            Pin(
                2166,
                "23081404fe1cc7338c013a4beec133637147d60472c06ab64ff88ee3d028a7b5",
            ),
        ),
        (
            "ivector/final.dubm",
            Pin(
                168048,
                "7dffe22bd992d7274fba925632bded4756d82dfd9b962d3c703110251fdf35b8",
            ),
        ),
        (
            "ivector/final.ie",
            Pin(
                9927287,
                "94f2558d00fe199ac01409281352eb16707ec075baaf9cc0d7b53011583cfa0e",
            ),
        ),
        (
            "ivector/final.mat",
            Pin(
                44975,
                "956577d396b636fe359b4321f10df5ed6a76bdfdec366b4a2b7d3242e524f04f",
            ),
        ),
        (
            "ivector/global_cmvn.stats",
            Pin(
                1077,
                "c600cbf4acfbfac99d587040d48dc31129cd635b112ff15bfa2e9d3b0cece1f8",
            ),
        ),
        (
            "ivector/online_cmvn.conf",
            Pin(
                95,
                "a2f3571754b64297cb7efb2e7ca3df61995c5a45fcbb97188f90613552bb2dfe",
            ),
        ),
        (
            "ivector/splice.conf",
            Pin(
                35,
                "9f0c5f7c82d18eaf25d8bce470efa9f7741f88411fe428774bc0a9bb69a24756",
            ),
        ),
    ],
};

#[cfg(windows)]
pub(super) const CLI: Package = Package {
    path: "whisper-v1.8.3-x64",
    url: "https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.3/whisper-bin-x64.zip",
    pin: Pin(
        3968674,
        "d824b1e37599f882b396e73f1ee0bfd5d0529f700314c48311dcbd00b803321d",
    ),
    prefix: "Release/",
    entries: &[
        (
            "ggml-base.dll",
            Pin(
                536064,
                "61c9c57f49f380896ed54ed3f71735e10a2d986f482c2b0a55e72b47f731b193",
            ),
        ),
        (
            "ggml-cpu.dll",
            Pin(
                683008,
                "eb2f1d023e51c40b27463b5ab165600eb48cb60323740f400b1b62e1c8706c56",
            ),
        ),
        (
            "ggml.dll",
            Pin(
                67584,
                "bcfeaf6e5b59c315fc36e290715aa7a84b22461e968543c13dfcf57df7b1b81d",
            ),
        ),
        (
            "whisper-cli.exe",
            Pin(
                480768,
                "0ff971e410240a0b97117432d771245698f376e06105c011959d2bfc4bb23311",
            ),
        ),
        (
            "whisper.dll",
            Pin(
                483840,
                "4037a6567fbb08fc7efda18e4d128a95df9c31ba171af20439d1a93b785d007e",
            ),
        ),
    ],
};

pub(super) const BASE: Package = Package {
    path: "ggml-base-q5_1.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin",
    pin: Pin(
        59707625,
        "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
    ),
    prefix: "",
    entries: &[],
};

pub(super) const SMALL: Package = Package {
    path: "ggml-small-q5_1.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin",
    pin: Pin(
        190085487,
        "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    ),
    prefix: "",
    entries: &[],
};

pub(super) const VAD: Package = Package {
    path: "ggml-silero-v6.2.0.bin",
    url: "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v6.2.0.bin",
    pin: Pin(
        885098,
        "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987",
    ),
    prefix: "",
    entries: &[],
};
