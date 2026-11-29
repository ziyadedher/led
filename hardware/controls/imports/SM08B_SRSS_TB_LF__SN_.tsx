import type { ChipProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["pin1"],
  pin2: ["pin2"],
  pin3: ["pin3"],
  pin4: ["pin4"],
  pin5: ["pin5"],
  pin6: ["pin6"],
  pin7: ["pin7"],
  pin8: ["pin8"],
  pin9: ["pin9"],
  pin10: ["pin10"]
} as const

export const SM08B_SRSS_TB_LF__SN_ = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={pinLabels}
      supplierPartNumbers={{
  "jlcpcb": [
    "C160407"
  ]
}}
      manufacturerPartNumber="SM08B-SRSS-TB(LF)(SN)"
      footprint={<footprint>
        <smtpad portHints={["pin1"]} pcbX="-3.499866mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin2"]} pcbX="-2.5019mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin3"]} pcbX="-1.501902mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin4"]} pcbX="-0.501904mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin5"]} pcbX="0.500126mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin6"]} pcbX="1.498092mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin7"]} pcbX="2.49809mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin8"]} pcbX="3.499866mm" pcbY="2.0000087mm" width="0.5999988mm" height="1.5500096mm" shape="rect" />
<smtpad portHints={["pin9"]} pcbX="4.800092mm" pcbY="-1.8750153mm" width="1.1999976mm" height="1.7999964mm" shape="rect" />
<smtpad portHints={["pin10"]} pcbX="-4.800092mm" pcbY="-1.8750153mm" width="1.1999976mm" height="1.7999964mm" shape="rect" />
<silkscreenpath route={[{"x":-3.8188391999999567,"y":-2.637497900000085},{"x":3.8188645999999835,"y":-2.637497900000085}]} />
<silkscreenpath route={[{"x":4.031132400000047,"y":1.662493500000096},{"x":5.099989800000003,"y":1.662493500000096},{"x":5.099989800000003,"y":-0.7375017000000526}]} />
<silkscreenpath route={[{"x":-4.0311324000001605,"y":1.662493500000096},{"x":-5.099989800000117,"y":1.662493500000096},{"x":-5.099989800000117,"y":-0.7375017000000526}]} />
<silkscreentext text="{NAME}" pcbX="-0.0127mm" pcbY="3.7874087mm" anchorAlignment="center" fontSize="1mm" />
<courtyardoutline outline={[{"x":-5.650090800000157,"y":3.0250135},{"x":5.650090800000044,"y":3.0250135},{"x":5.650090800000044,"y":-3.0250135},{"x":-5.650090800000157,"y":-3.0250135},{"x":-5.650090800000157,"y":3.0250135}]} />
      </footprint>}
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C160407.obj?uuid=122559110c8c4a46aac4f38cdd5e454e",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C160407.step?uuid=122559110c8c4a46aac4f38cdd5e454e",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: 3.5, y: 0.45673080000003674, z: -0.01 },
      }}
      {...props}
    />
  )
}