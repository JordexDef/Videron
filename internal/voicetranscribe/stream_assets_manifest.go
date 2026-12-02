package voicetranscribe

// Runtime archives are the native libraries from Alpha Cephei’s official PyPI
// wheels. Python is not installed or executed. Both model archives are published
// by Alpha Cephei at https://alphacephei.com/vosk/models under Apache-2.0.
// Model identities were cross-checked against the upstream model-list.json.

var streamMac = streamPack{
	directory: "runtime-0.3.44-macos-universal",
	prefix:    "vosk/",
	url:       "https://files.pythonhosted.org/packages/44/19/5e8299237bc2005c3d155d3b48adba6fd6484465ad5c970302fc1d37947d/vosk-0.3.44-py3-none-macosx_10_6_universal2.whl",
	archive:   asset{4710953, "029d0b3d6a5cff874c575b8a5814a4cccfb37608cff52e846c02a8c67a882801"},
	files: map[string]asset{
		"libvosk.dyld": {12533472, "82fdfba0dde392a7dbba70f9c1a17f6e3da27a50444a9f53939508525a1e6fdf"},
	},
}

var streamLinuxARM = streamPack{
	directory: "runtime-0.3.45-linux-arm64",
	prefix:    "vosk/",
	url:       "https://files.pythonhosted.org/packages/a4/23/3130a69fa0bf4f5566a52e415c18cd854bf561547bb6505666a6eb1bb625/vosk-0.3.45-py3-none-manylinux2014_aarch64.whl",
	archive:   asset{2368543, "54efb47dd890e544e9e20f0316413acec7f8680d04ec095c6140ab4e70262704"},
	files: map[string]asset{
		"libvosk.so": {7496288, "0e9df29f060a93cf3df3263a4d3635e1b75688a5fd84e86ade1599372e3c9597"},
	},
}

var streamLinuxAMD = streamPack{
	directory: "runtime-0.3.45-linux-amd64",
	prefix:    "vosk/",
	url:       "https://files.pythonhosted.org/packages/fc/ca/83398cfcd557360a3d7b2d732aee1c5f6999f68618d1645f38d53e14c9ff/vosk-0.3.45-py3-none-manylinux_2_12_x86_64.manylinux2010_x86_64.whl",
	archive:   asset{7173758, "25e025093c4399d7278f543568ed8cc5460ac3a4bf48c23673ace1e25d26619f"},
	files: map[string]asset{
		"libvosk.so": {25986496, "85c4654de3acdeb99abab86eeb2a6e603927d37089597c0fcc33d8638dc2ccaf"},
	},
}

var streamWindows = streamPack{
	directory: "runtime-0.3.45-windows-amd64",
	prefix:    "vosk/",
	url:       "https://files.pythonhosted.org/packages/c0/4c/deb0861f7da9696f8a255f1731bb73e9412cca29c4b3888a3fcb2a930a59/vosk-0.3.45-py3-none-win_amd64.whl",
	archive:   asset{13997596, "6994ddc68556c7e5730c3b6f6bad13320e3519b13ce3ed2aa25a86724e7c10ac"},
	files: map[string]asset{
		"libgcc_s_seh-1.dll":  {606425, "201bf8a54ebb490f93ea4beb20740a483bf67036b90b5720f32d0c746a72d1e9"},
		"libstdc++-6.dll":     {26619146, "a1d96a848a567d7657e152cfe92e2fd62da412968cc11ec8bdb04bf20ebc5747"},
		"libvosk.dll":         {26447872, "9331c2f6a32cf77141af27c9750e79532718f51bbc2e3cea3c60f14ca4251e4e"},
		"libwinpthread-1.dll": {366907, "92caeb8a4ea281c674003462a233f3b445b685b0a6f93eb11254feda2dda9cde"},
	},
}

var streamEnglish = streamPack{
	directory: "vosk-model-small-en-us-0.15",
	prefix:    "vosk-model-small-en-us-0.15/",
	url:       "https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip",
	archive:   asset{41205931, "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498"},
	files: map[string]asset{
		"README":                         {199, "c0cf286e4f7783306c5f6469b37db69228fb16803b03cae661edb2d7bba64ebb"},
		"am/final.mdl":                   {15962575, "75370a0137f9daf8f469dedd7daa4513ae7a621f03240c6e512e2b50b656a7b6"},
		"conf/mfcc.conf":                 {131, "1e2228006d01d805ad1c267fee9f79709ca87ac51bd82b0e3f5c69ba543f0fc4"},
		"conf/model.conf":                {290, "8f14cb1eeb07c762c371db648c6be688d347236155ca0f64fb13b6567a8ce81f"},
		"graph/Gr.fst":                   {24013795, "023c8b7e30704a9e37765c635c252e608a02f361235bf94abdcf2a5225d85b20"},
		"graph/HCLr.fst":                 {22416994, "5caafba3081e1646545ac6bff0dd7a318e53dcbdc86f237909ce1d2ac1293d34"},
		"graph/disambig_tid.int":         {102, "9ad87cc166d0998f08f758f47a6223a120dfffcbee805c4849c3aa5e6bb3c0fc"},
		"graph/phones/word_boundary.int": {1761, "da199d9c991e0e84681ddbb34627b915b26302d50a8fdaa23c51e2bc3a50b5c3"},
		"ivector/final.dubm":             {168048, "8c5d7dd69d2122313baaf19f61f35dd3fa18b70c62ac0687e311e1c46e6daca7"},
		"ivector/final.ie":               {8288887, "3f37faf90c375b9e4740b569398b5829ed9cc07d19be6d441f72c3b71d7efcc6"},
		"ivector/final.mat":              {44975, "ddd83586dc5f928cda8738b922c85ffe38fc789cb5f9151a712ca12f37265382"},
		"ivector/global_cmvn.stats":      {1080, "33be09afcc80059847a275c3d043b51f1ab954c7c2438ddbbf4745e8ba144ff9"},
		"ivector/online_cmvn.conf":       {95, "a2f3571754b64297cb7efb2e7ca3df61995c5a45fcbb97188f90613552bb2dfe"},
		"ivector/splice.conf":            {35, "9f0c5f7c82d18eaf25d8bce470efa9f7741f88411fe428774bc0a9bb69a24756"},
	},
}

var streamRussian = streamPack{
	directory: "vosk-model-small-ru-0.22",
	prefix:    "vosk-model-small-ru-0.22/",
	url:       "https://alphacephei.com/vosk/models/vosk-model-small-ru-0.22.zip",
	archive:   asset{46236750, "961d5ff98a17f4aa6de69864d0aa71fa5bac682301d2b5d17a3f24c5c99a46d4"},
	files: map[string]asset{
		"README":                         {660, "b662517cacda14945e159538d6dd8faff23bd706e024c4fb338b6013c9939b9e"},
		"am/final.mdl":                   {15862383, "36d67b53dc90d96ea48097f9e17e7c5937689ad76cb8bed25091317bbaf25919"},
		"conf/mfcc.conf":                 {131, "1e2228006d01d805ad1c267fee9f79709ca87ac51bd82b0e3f5c69ba543f0fc4"},
		"conf/model.conf":                {289, "dd7178da0e99fdbe489816c1e9702c3daa28e02accacc2993e0becb7af33b80c"},
		"graph/Gr.fst":                   {32288259, "189b4f67c69eb34b9d8b47b12f184665e5445667ca5264579b61c6b9eb2cef1e"},
		"graph/HCLr.fst":                 {32993810, "0b096f4676f306aa3e60d2244ef1e24c5c699b8794acf3c3946b59bcc9dca831"},
		"graph/disambig_tid.int":         {25, "c3af3dbc5eb301c4b282480d785c04b1642a8db83210a12332e9790e50146fd2"},
		"graph/phones/word_boundary.int": {2166, "23081404fe1cc7338c013a4beec133637147d60472c06ab64ff88ee3d028a7b5"},
		"ivector/final.dubm":             {168048, "7dffe22bd992d7274fba925632bded4756d82dfd9b962d3c703110251fdf35b8"},
		"ivector/final.ie":               {9927287, "94f2558d00fe199ac01409281352eb16707ec075baaf9cc0d7b53011583cfa0e"},
		"ivector/final.mat":              {44975, "956577d396b636fe359b4321f10df5ed6a76bdfdec366b4a2b7d3242e524f04f"},
		"ivector/global_cmvn.stats":      {1077, "c600cbf4acfbfac99d587040d48dc31129cd635b112ff15bfa2e9d3b0cece1f8"},
		"ivector/online_cmvn.conf":       {95, "a2f3571754b64297cb7efb2e7ca3df61995c5a45fcbb97188f90613552bb2dfe"},
		"ivector/splice.conf":            {35, "9f0c5f7c82d18eaf25d8bce470efa9f7741f88411fe428774bc0a9bb69a24756"},
	},
}
