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
  pin10: ["pin10"],
  pin11: ["pin11"],
  pin12: ["pin12"],
  pin13: ["pin13"],
  pin14: ["pin14"],
  pin15: ["pin15"],
  pin16: ["pin16"]
} as const

export const DC3_2_54_16PAS = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={pinLabels}
      supplierPartNumbers={{
  "jlcpcb": [
    "C2977594"
  ]
}}
      manufacturerPartNumber="DC3-2.54-16PAS"
      footprint={<footprint insertionDirection="from_above">
        <platedhole  portHints={["pin1"]} pcbX="-8.89mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin2"]} pcbX="-8.89mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin3"]} pcbX="-6.35mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin4"]} pcbX="-6.35mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin5"]} pcbX="-3.81mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin6"]} pcbX="-3.81mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin7"]} pcbX="-1.27mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin8"]} pcbX="-1.27mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin9"]} pcbX="1.27mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin10"]} pcbX="1.27mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin11"]} pcbX="3.81mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin12"]} pcbX="3.81mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin13"]} pcbX="6.35mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin14"]} pcbX="6.35mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin15"]} pcbX="8.89mm" pcbY="-1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<platedhole  portHints={["pin16"]} pcbX="8.89mm" pcbY="1.27mm" outerDiameter="1.524mm" holeDiameter="1.09982mm" shape="circle" />
<silkscreenpath route={[{"x":14.274799999999985,"y":4.521200000000007},{"x":14.274799999999985,"y":-4.478781999999981}]} />
<silkscreenpath route={[{"x":12.877799999999993,"y":3.293364000000011},{"x":12.877799999999993,"y":-3.2765999999999877}]} />
<silkscreenpath route={[{"x":-14.221459999999993,"y":4.521200000000007},{"x":14.279880000000006,"y":4.521200000000007}]} />
<silkscreenpath route={[{"x":-14.249400000000023,"y":-4.478781999999981},{"x":-14.249400000000023,"y":4.521200000000007}]} />
<silkscreenpath route={[{"x":-12.827000000000012,"y":-3.2765999999999877},{"x":-12.827000000000012,"y":3.293364000000011}]} />
<silkscreenpath route={[{"x":-14.196060000000003,"y":-4.4957999999999885},{"x":14.299945999999991,"y":-4.4957999999999885}]} />
<silkscreenpath route={[{"x":-12.818364000000003,"y":3.3020000000000067},{"x":12.880085999999991,"y":3.3020000000000067}]} />
<silkscreenpath route={[{"x":-11.785600000000002,"y":-3.174999999999983},{"x":-11.150599999999997,"y":-2.539999999999992},{"x":-10.464799999999997,"y":-3.2257999999999925},{"x":-10.464799999999997,"y":-3.251199999999997}]} />
<silkscreenpath route={[{"x":-2.5907999999999873,"y":-2.311399999999992},{"x":-2.5907999999999873,"y":-4.470399999999998}]} />
<silkscreenpath route={[{"x":-2.5907999999999873,"y":-2.2605999999999824},{"x":2.6162000000000063,"y":-2.2605999999999824},{"x":2.6162000000000063,"y":-4.470399999999998},{"x":2.641599999999997,"y":-4.4957999999999885}]} />
<silkscreenpath route={[{"x":-12.827000000000012,"y":-3.3019999999999925},{"x":-2.6162000000000063,"y":-3.3019999999999925},{"x":-2.5907999999999873,"y":-3.2765999999999877}]} />
<silkscreenpath route={[{"x":2.641599999999997,"y":-3.3273999999999972},{"x":2.641599999999997,"y":-3.3019999999999925},{"x":12.877799999999993,"y":-3.3019999999999925}]} />
<silkscreentext text="{NAME}" pcbX="0.0254mm" pcbY="5.5466mm" anchorAlignment="center" fontSize="1mm" />
<fabricationnotepath route={[{"x":-11.811000000000007,"y":-3.3019999999999925},{"x":-10.464799999999997,"y":-3.3019999999999925},{"x":-11.150599999999997,"y":-2.539999999999992},{"x":-11.811000000000007,"y":-3.3019999999999925}]} strokeWidth="0mm" isFilled hasStroke={false} />
<fabricationnotepath route={[{"x":-1.99999600000001,"y":-4.399991199999974},{"x":-13.95996700000002,"y":-4.399991199999974},{"x":-13.95996700000002,"y":4.399991200000002},{"x":13.959967000000006,"y":4.399991200000002},{"x":13.959967000000006,"y":-4.399991199999974},{"x":1.99999600000001,"y":-4.399991199999974},{"x":1.99999600000001,"y":-4.319981199999972},{"x":1.99999600000001,"y":-4.009999599999986},{"x":1.99999600000001,"y":-3.7999923999999794},{"x":13.199999000000005,"y":-3.7999923999999794},{"x":13.199999000000005,"y":3.799992400000008},{"x":-13.199999000000005,"y":3.799992400000008},{"x":-13.199999000000005,"y":-3.7999923999999794},{"x":-1.99999600000001,"y":-3.7999923999999794},{"x":-1.99999600000001,"y":-4.399991199999974}]} strokeWidth="0mm" isFilled hasStroke={false} />
<courtyardoutline outline={[{"x":-14.20996700000002,"y":4.799978199999998},{"x":14.209967000000006,"y":4.799978199999998},{"x":14.209967000000006,"y":-4.600003999999984},{"x":-14.20996700000002,"y":-4.600003999999984},{"x":-14.20996700000002,"y":4.799978199999998}]} />
      </footprint>}
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C2977594.obj?uuid=20dc7cf4168b42d3ab78a2412575e9e9",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C2977594.step?uuid=20dc7cf4168b42d3ab78a2412575e9e9",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: 11.420000500000015, y: 4.400012899999993, z: -0.20000660000000048 },
      }}
      {...props}
    />
  )
}