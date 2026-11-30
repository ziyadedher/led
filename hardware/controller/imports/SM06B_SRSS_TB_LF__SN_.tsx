import type { ChipProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["pin1"],
  pin2: ["pin2"],
  pin3: ["pin3"],
  pin4: ["pin4"],
  pin5: ["pin5"],
  pin6: ["pin6"],
  pin7: ["pin7"],
  pin8: ["pin8"]
} as const

export const SM06B_SRSS_TB_LF__SN_ = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={pinLabels}
      supplierPartNumbers={{
  "jlcpcb": [
    "C160405"
  ]
}}
      manufacturerPartNumber="SM06B-SRSS-TB(LF)(SN)"
      footprint={<footprint>
        <smtpad portHints={["pin1"]} pcbX="-2.499995mm" pcbY="2.0500086mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin2"]} pcbX="-1.499743mm" pcbY="2.0500086mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin3"]} pcbX="-0.499745mm" pcbY="2.0500086mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin4"]} pcbX="0.500253mm" pcbY="2.0500086mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin5"]} pcbX="1.500251mm" pcbY="2.0500086mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin6"]} pcbX="2.500249mm" pcbY="2.0500086mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin7"]} pcbX="3.799967mm" pcbY="-1.8250154mm" width="1.499997mm" height="1.999996mm" shape="rect" />
<smtpad portHints={["pin8"]} pcbX="-3.799967mm" pcbY="-1.8250154mm" width="1.499997mm" height="1.999996mm" shape="rect" />
<silkscreenpath route={[{"x":-3.9998904000000266,"y":1.725015600000006},{"x":-3.0310073999999076,"y":1.725015600000006}]} />
<silkscreenpath route={[{"x":3.0312613999999485,"y":1.725015600000006},{"x":4.000068199999987,"y":1.725015600000006}]} />
<silkscreenpath route={[{"x":4.000068199999987,"y":1.725015600000006},{"x":4.000068199999987,"y":-0.5938519999999698}]} />
<silkscreenpath route={[{"x":-3.9998904000000266,"y":1.725015600000006},{"x":-3.9998904000000266,"y":-0.5938519999999698}]} />
<silkscreenpath route={[{"x":-2.818714200000045,"y":-2.524963200000002},{"x":2.8188920000000053,"y":-2.524963200000002}]} />
<silkscreentext text="{NAME}" pcbX="0.002921mm" pcbY="4.1676086mm" anchorAlignment="center" fontSize="1mm" />
<courtyardoutline outline={[{"x":-4.799965499999985,"y":3.075013399999989},{"x":4.799965499999871,"y":3.075013399999989},{"x":4.799965499999871,"y":-3.075013399999989},{"x":-4.799965499999985,"y":-3.075013399999989},{"x":-4.799965499999985,"y":3.075013399999989}]} />
      </footprint>}
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C160405.obj?uuid=e3c5d11fe8d04984a00e78e2fbfebf8b",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C160405.step?uuid=e3c5d11fe8d04984a00e78e2fbfebf8b",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: 2.4999238000000332, y: 0.3445008999999346, z: -0.01 },
      }}
      {...props}
    />
  )
}